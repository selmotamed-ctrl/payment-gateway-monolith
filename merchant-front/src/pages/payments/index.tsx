import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgPage as ScreenContainer, PgStack} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {StateView} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import type { TableHeader } from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";

import {PgProviderBadge, StatusBadge, type BadgeTone} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {MonoRef} from "@pg/ui";

/**
 * The merchant attempt DTO (`merchantAttemptListSelect`). Core returns
 * `railCode` / `amount` / `commission` / `net` / `customerLabel` / `confirmedAt`;
 * the older column names stay accepted so a partially upgraded edge cannot
 * render `undefined` in the table.
 */
type Payment = {
    id?: string | null;
    reference?: string | null;
    railCode?: string | null;
    railId?: string | null;
    status?: string | null;
    amount?: string | null;
    totalChargedAmount?: string | null;
    requestedAmount?: string | null;
    currency?: string | null;
    commission?: string | null;
    platformCommissionAmount?: string | null;
    net?: string | null;
    netMerchantAmount?: string | null;
    applicationId?: string | null;
    customerLabel?: string | null;
    createdAt?: string | null;
    confirmedAt?: string | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    providerIdentity?: Record<string, unknown> | null;
};

const textOrDash = (value: unknown): string =>
    typeof value === "string" && value.trim().length > 0 ? value : "—";

const firstText = (...values: unknown[]): string | null => {
    for (const value of values) {
        if (typeof value === "string" && value.trim().length > 0) {
            return value;
        }
    }
    return null;
};

const PaymentReference = ({ row }: { row: Payment }) =>
    row.reference ? <MonoRef value={row.reference} truncate={18} /> : <>—</>;

const ApplicationReference = ({ row }: { row: Payment }) =>
    row.applicationId ? <MonoRef value={row.applicationId} truncate={14} /> : <>—</>;

const PaymentsPage = dc(() => {
    const { t } = useLocale();
    const rows = ref<Payment[]>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const search = ref<string | null>(null);

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            const response = await api.get(urlsMap.paymentsList, {
                params: {
                    search: search.value || undefined,
                },
            });
            const payload = response.data?.data ?? response.data ?? {};
            rows.value = payload.payments ?? payload.rows ?? payload.items ?? [];
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            rows.value = [];
        } finally {
            loading.value = false;
        }
    };

    void load();

    const statusTone = (status: string): BadgeTone => {
        switch (status) {
            case "SUCCEEDED":
                return "success";
            case "FAILED":
            case "BLOCKED":
            case "CANCELLED":
                return "danger";
            case "UNKNOWN":
            case "VERIFYING":
                return "warning";
            default:
                return "info";
        }
    };

    const headers: TableHeader<Payment>[] = [
        {
            key: "reference",
            label: "Reference",
            Value: PaymentReference,
        },
        { key: "railCode", label: "Rail Code", value: (row) => textOrDash(firstText(row.railCode, row.railId)) },
        {
            key: "provider",
            label: "Provider",
            Value: ({ row }: { row: Payment }) => {
                const source = row.providerSource ?? (row.providerIdentity?.providerSource as string | undefined) ?? "";
                const environment = row.providerEnvironment ?? (row.providerIdentity?.providerEnvironment as string | undefined) ?? "";
                if (!source && !environment) return <>—</>;
                return <PgProviderBadge providerSource={source} providerEnvironment={environment} executionPlane="LIVE" showEnvironment={true} showPlane={true} size="sm" />;
            },
        },
        {
            key: "status",
            label: "Status",
            Value: ({ row }: { row: Payment }) => (
                <StatusBadge status={textOrDash(row.status)} toneOverride={statusTone(row.status ?? "")} />
            ),
        },
        {
            key: "amount",
            label: "Amount",
            Value: ({ row }: { row: Payment }) => (
                <MoneyDisplay
                    amount={firstText(row.amount, row.totalChargedAmount, row.requestedAmount)}
                    currency={row.currency ?? "LYD"}
                    size="sm"
                />
            ),
        },
        {
            key: "commission",
            label: "Commission",
            Value: ({ row }: { row: Payment }) => (
                <MoneyDisplay
                    amount={firstText(row.commission, row.platformCommissionAmount)}
                    currency={row.currency ?? "LYD"}
                    size="sm"
                />
            ),
        },
        {
            key: "net",
            label: "Net",
            Value: ({ row }: { row: Payment }) => (
                <MoneyDisplay
                    amount={firstText(row.net, row.netMerchantAmount)}
                    currency={row.currency ?? "LYD"}
                    size="sm"
                    colorSign
                />
            ),
        },
        { key: "customerLabel", label: "Customer", value: (row) => textOrDash(row.customerLabel) },
        {
            key: "applicationId",
            label: "Application",
            Value: ApplicationReference,
        },
        { key: "createdAt", label: "Created At", value: (row) => textOrDash(row.createdAt) },
        { key: "confirmedAt", label: "Payment Complete", value: (row) => textOrDash(row.confirmedAt) },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={t("Payments")}
                    subtitle={t("Payment attempts, statuses, and settlement references.")}
                />

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <DataTable
                        title={t("Payments")}
                        data={rows.value}
                        headers={headers}
                        loading={loading.value}
                        showNumber={true}
                        xlsx={false}
                        noElevation={true}
                        searchValue={search.value}
                        setSearchValue={(value) => (search.value = value)}
                    />
                )}
            </PgStack>
        </ScreenContainer>
    );
});

export default PaymentsPage;
