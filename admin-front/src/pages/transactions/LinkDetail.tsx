import { ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import {
    ApiTable,
    DescriptionList,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgButton,
    PgPage,
    PgStack,
    StateView,
    StatusBadge,
    SurfaceCard,
    formatHumanStatus,
    type TableHeader,
} from "@pg/ui";
import { formatDateTime } from "@/components/ledger/format";
import { urlsMap } from "@/constants/urlsMap";
import { api } from "@/state/api";
import { dc } from "@/utils/dc";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { useLocale } from "@/utils/vael-compat";
import type { PaymentLinkRow } from "@/pages/applications";
import type { TransactionRow } from "./types";

export default dc(
    () => {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const link = ref<PaymentLinkRow | null>(null);
        const error = ref("");
        const search = ref<string | null>(null);
        let sequence = 0;

        const load = async () => {
            const request = ++sequence;
            const id = String(route.params.id);
            link.value = null;
            error.value = "";
            search.value = null;
            try {
                const response = await api.get(urlsMap.paymentLinksList, { params: { linkId: id, pageSize: 1 } });
                if (request !== sequence) return;
                const row = (response.data?.data ?? response.data)?.paymentLinks?.[0];
                if (row?.id === id) link.value = row;
                else error.value = t("Payment link not found");
            } catch (cause) {
                if (request === sequence) error.value = extractApiErrorMessage(cause);
            }
        };
        watch(() => route.params.id, load, { immediate: true });

        const headers: TableHeader<TransactionRow>[] = [
            {
                key: "reference",
                sortable: false,
                label: "Reference",
                value: (row) => row.reference,
                Value: ({ row }) => (
                    <PgButton variant="text" size="small" onClick={() => void router.push({ name: "PaymentAttemptDetail", params: { id: row.id } })}>
                        {row.reference}
                    </PgButton>
                ),
            },
            {
                key: "status",
                sortKey: "status",
                label: "Status",
                value: (row) => row.status,
                Value: ({ row }) => <StatusBadge status={row.status} label={t(formatHumanStatus(row.status))} />,
            },
            { key: "rail", sortable: false, label: "Rail", value: (row) => row.rail.nameEn },
            { key: "gateway", sortable: false, label: "Gateway", value: (row) => row.gateway.name },
            {
                key: "amount",
                sortKey: "requestedAmount",
                label: "Requested",
                value: (row) => row.requestedAmount ?? "",
                Value: ({ row }) =>
                    row.requestedAmount === null ? (
                        <span>{t("Restricted")}</span>
                    ) : (
                        <MoneyDisplay amount={row.requestedAmount} currency={row.currency} />
                    ),
            },
            { key: "createdAt", sortKey: "createdAt", label: "Created", value: (row) => formatDateTime(row.createdAt) },
        ];

        const content = (row: PaymentLinkRow) => (
            <PgStack gap="lg">
                <div
                    style={{
                        display: "grid",
                        gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                        gap: "var(--pg-space-section)",
                    }}
                >
                    <SurfaceCard title={t("Payment link")}>
                        <DescriptionList
                            items={[
                                { label: t("Link key"), value: <MonoRef value={row.key} /> },
                                {
                                    label: t("Merchant"),
                                    value: (
                                        <PgButton
                                            variant="text"
                                            size="small"
                                            onClick={() => void router.push({ name: "MerchantDetail", params: { id: row.merchant.id } })}
                                        >
                                            {row.merchant.tradeName || row.merchant.legalName}
                                        </PgButton>
                                    ),
                                },
                                {
                                    label: t("Merchant application"),
                                    value: (
                                        <PgButton
                                            variant="text"
                                            size="small"
                                            onClick={() => void router.push({ name: "ApplicationDetail", params: { id: row.application.id } })}
                                        >
                                            {row.application.name}
                                        </PgButton>
                                    ),
                                },
                                {
                                    label: t("Wallet"),
                                    value: (
                                        <PgButton
                                            variant="text"
                                            size="small"
                                            onClick={() => void router.push({ name: "WalletDetail", params: { id: row.walletId } })}
                                        >
                                            {t("Open wallet")}
                                        </PgButton>
                                    ),
                                },
                            ]}
                        />
                    </SurfaceCard>
                    <SurfaceCard title={t("Amount and usage")}>
                        <DescriptionList
                            items={[
                                { label: t("State"), value: <StatusBadge status={row.state} label={t(formatHumanStatus(row.state))} /> },
                                { label: t("Amount"), value: <MoneyDisplay amount={row.amount} currency={row.currency} /> },
                                { label: t("Fee bearer"), value: t(formatHumanStatus(row.feeBearer)) },
                                {
                                    label: t("Confirmed payments"),
                                    value: String(row.confirmedCount) + " / " + (row.infiniteUse ? "∞" : String(row.useCount)),
                                },
                                { label: t("Active reservations"), value: String(row.activeLockedCount) },
                                { label: t("Created"), value: formatDateTime(row.createdAt) },
                                { label: t("Expires"), value: row.expiresAt ? formatDateTime(row.expiresAt) : t("No expiry") },
                            ]}
                        />
                    </SurfaceCard>
                </div>
                <SurfaceCard title={t("Payment attempts")} noPadding>
                    <ApiTable<TransactionRow>
                        key={row.id}
                        title={t("Payment attempts")}
                        url={urlsMap.transactionsList}
                        headers={headers}
                        noElevation
                        xlsx={false}
                        localSearch={false}
                        searchValue={search.value}
                        setSearchValue={(value) => (search.value = value)}
                        numberOfItemsPerPage={10}
                        numberOfItemsPerPageChoices={false}
                        apiDataExtractor={(data) => (data as { transactions?: TransactionRow[] }).transactions ?? []}
                        apiTotalExtractor={(data) => Number((data as { total?: number }).total ?? 0)}
                        onRefresh={(table, refresh) =>
                            void refresh({
                                queryParams: {
                                    linkId: row.id,
                                    page: table.page,
                                    pageSize: 10,
                                    ...(search.value ? { search: search.value } : {}),
                                    ...(table.sortKey ? { sortKey: table.sortKey, sortDirection: table.sortDirection } : {}),
                                },
                            })
                        }
                    />
                </SurfaceCard>
            </PgStack>
        );

        return () => (
            <PgPage>
                <PgStack gap="lg">
                    <PageHeader
                        title={link.value?.merchant.tradeName || link.value?.merchant.legalName || t("Payment link")}
                        subtitle={t("Payment link")}
                    >
                        <PgButton variant="text" onClick={() => void router.push({ name: "PaymentLinks" })}>
                            {t("Payment links")}
                        </PgButton>
                    </PageHeader>
                    {link.value ? content(link.value) : <StateView loading={!error.value} error={error.value} onRetry={() => void load()} />}
                </PgStack>
            </PgPage>
        );
    },
    { rerender: true },
);
