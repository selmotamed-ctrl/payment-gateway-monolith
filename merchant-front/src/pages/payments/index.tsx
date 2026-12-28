import { dc } from "@/utils/dc";
import { useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgButton,
    PgPage as ScreenContainer,
    PgProviderBadge,
    PgStack,
    StatusBadge,
    TableRowActions,
    type BadgeTone,
    type TableHeader,
} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { copyToClipboard } from "@/utils/common";
import { showSnackBar } from "@/utils/snackBar";

/**
 * The merchant attempt DTO (`merchantAttemptListSelect`). Core returns
 * `railCode` / `amount` / `commission` / `net` / `customerLabel` / `confirmedAt`;
 * the older column names stay accepted so a partially upgraded edge cannot
 * render `undefined` in the table.
 */
type Payment = {
    id?: string | null;
    reference?: string | null;
    linkId?: string | null;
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

const PaymentsPage = dc(() => {
    const { t } = useLocale();
    const router = useRouter();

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

    const openPayment = (row: Payment) => {
        if (row.id) {
            void router.push({ name: "PaymentDetail", params: { id: row.id } });
        }
    };

    const headers: TableHeader<Payment>[] = [
        {
            key: "reference",
            label: "Reference",
            sortKey: "reference",
            value: (row) => textOrDash(row.reference),
            Value: ({ row }: { row: Payment }) =>
                row.reference ? (
                    row.id ? (
                        <PgButton size="small" variant="text" onClick={() => openPayment(row)}>
                            <span class="pg-mono" dir="ltr">
                                {row.reference.length > 18 ? `${row.reference.slice(0, 18)}…` : row.reference}
                            </span>
                        </PgButton>
                    ) : (
                        <MonoRef value={row.reference} truncate={18} />
                    )
                ) : (
                    <>—</>
                ),
        },
        { key: "railCode", label: "Rail Code", value: (row) => textOrDash(firstText(row.railCode, row.railId)) },
        {
            key: "provider",
            label: "Provider",
            value: (row) =>
                [row.providerSource, row.providerEnvironment, "LIVE"].filter(Boolean).join(" · ") || "—",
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
            sortKey: "status",
            Value: ({ row }: { row: Payment }) => (
                <StatusBadge status={textOrDash(row.status)} toneOverride={statusTone(row.status ?? "")} />
            ),
        },
        {
            key: "amount",
            label: "Amount",
            sortKey: "amount",
            value: (row) => textOrDash(firstText(row.amount, row.totalChargedAmount, row.requestedAmount)),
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
            value: (row) => textOrDash(firstText(row.commission, row.platformCommissionAmount)),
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
            value: (row) => textOrDash(firstText(row.net, row.netMerchantAmount)),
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
            value: (row) => textOrDash(row.applicationId),
            Value: ({ row }: { row: Payment }) =>
                row.applicationId ? (
                    <PgButton
                        size="small"
                        variant="text"
                        onClick={() => void router.push({ name: "ApplicationDetail", params: { id: row.applicationId! } })}
                    >
                        <span class="pg-mono" dir="ltr">{`${row.applicationId.slice(0, 8)}…`}</span>
                    </PgButton>
                ) : (
                    <>—</>
                ),
        },
        { key: "createdAt", label: "Created At", sortKey: "createdAt", value: (row) => textOrDash(row.createdAt) },
        { key: "confirmedAt", label: "Payment Complete", sortKey: "confirmedAt", value: (row) => textOrDash(row.confirmedAt) },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }: { row: Payment }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Open"),
                        icon: "mdi-text-search",
                        disabled: !row.id,
                        onClick: () => openPayment(row),
                    }}
                    items={[
                        {
                            key: "link",
                            label: t("Open payment link"),
                            icon: "mdi-link-variant",
                            hidden: !row.linkId,
                            onClick: () => {
                                if (row.linkId) {
                                    void router.push({ name: "LinkDetail", params: { id: row.linkId } });
                                }
                            },
                        },
                        {
                            key: "application",
                            label: t("Open application"),
                            icon: "mdi-apps",
                            hidden: !row.applicationId,
                            onClick: () => {
                                if (row.applicationId) {
                                    void router.push({ name: "ApplicationDetail", params: { id: row.applicationId } });
                                }
                            },
                        },
                        {
                            key: "copy",
                            label: t("Copy reference"),
                            icon: "mdi-content-copy",
                            hidden: !row.reference,
                            onClick: () => {
                                if (row.reference) {
                                    copyToClipboard(row.reference);
                                    showSnackBar({ type: "success", message: t("Copied") });
                                }
                            },
                        },
                    ]}
                />
            ),
        },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={t("Payments")}
                    subtitle={t("Payment attempts, statuses, and settlement references.")}
                />

                {/* Server-driven via tableRegistry.Payments */}
                <DataTable
                    title={t("Payments")}
                    data={[]}
                    headers={headers}
                    loading={false}
                    showNumber={true}
                    xlsx={true}
                    noElevation={true}
                />
            </PgStack>
        </ScreenContainer>
    );
});

export default PaymentsPage;
