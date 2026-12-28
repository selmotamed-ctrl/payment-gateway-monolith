import { dc } from "@/utils/dc";
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import QRCode from "qrcode";
import {
    DescriptionList,
    EmptyState,
    FormModal,
    MetaPill,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgAutocomplete,
    PgButton,
    PgDialog,
    PgMetricStrip,
    PgPage as ScreenContainer,
    PgProviderBadge,
    PgStack,
    StateView,
    StatusBadge,
    SurfaceCard,
    type MetricItem,
    type TableHeader,
} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { SandboxBanner } from "@/features/sandbox/SandboxBanner";
import { api } from "@/state/api";
import { sandboxGet, sandboxPost } from "@/api/sandbox";
import { urlsMap } from "@/constants/urlsMap";
import { buildCheckoutUrl } from "@/utils/security/checkoutUrl";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { exportPaymentLinkPdf } from "./linkPdfExport";
import {
    attemptAmountOf,
    computeAvailableSlots,
    formatTimestamp,
    formatUses,
    normalizeLinkDetailPayload,
    railDisplayName,
    type LinkAttemptRecord,
    type LinkDetailPayload,
} from "./linkTypes";

const ATTEMPT_STATUS_FILTERS = [
    "ALL",
    "SUCCEEDED",
    "AWAITING_CUSTOMER",
    "VERIFYING",
    "UNKNOWN",
    "FAILED",
    "CANCELLED",
    "EXPIRED",
    "BLOCKED",
    "REFUNDED",
    "DISPUTED",
] as const;

export type PaymentLinkDetailViewProps = {
    sandbox: boolean;
};

export const PaymentLinkDetailView = dc(
    (props: PaymentLinkDetailViewProps) => {
        const { t, current } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const detail = ref<LinkDetailPayload | null>(null);
        const loading = ref(true);
        const error = ref<string | null>(null);
        const exporting = ref(false);
        const cancelling = ref(false);
        const statusFilter = ref<string>("ALL");
        const attemptSearch = ref<string | null>(null);
        const selectedAttempt = ref<LinkAttemptRecord | null>(null);
        const qrOpen = ref(false);
        const qrDataUrl = ref<string | null>(null);

        const locale = computed<"ar" | "en">(() => (current.value === "ar" ? "ar" : "en"));
        const linkId = () => String(route.params.id ?? "");

        const load = async () => {
            const id = linkId();
            if (!id) return;
            loading.value = true;
            error.value = null;
            try {
                if (props.sandbox) {
                    const data = await sandboxGet<Record<string, any>>(`/studio/links/${encodeURIComponent(id)}`);
                    detail.value = normalizeLinkDetailPayload(data);
                } else {
                    const [linkRes, attemptsRes] = await Promise.all([
                        api.get(urlsMap.linkDetail(id)),
                        api.get(urlsMap.linkAttempts(id)),
                    ]);
                    const linkData = linkRes.data?.data ?? linkRes.data ?? {};
                    const attemptsData = attemptsRes.data?.data ?? attemptsRes.data ?? {};
                    const attempts = (attemptsData.attempts ?? attemptsData.rows ?? attemptsData.items ?? []) as LinkAttemptRecord[];
                    detail.value = normalizeLinkDetailPayload(linkData, attempts);
                }
            } catch (e) {
                error.value = extractApiErrorMessage(e);
            } finally {
                loading.value = false;
            }
        };

        void load();
        watch(() => route.params.id, () => void load());

        const checkoutUrl = computed(() => (detail.value?.link.key ? buildCheckoutUrl(detail.value.link.key) : ""));
        const canCancel = computed(() => {
            const state = detail.value?.link.state ?? "";
            return Boolean(detail.value) && !["CANCELLED", "EXPIRED", "COMPLETED"].includes(state);
        });

        const availableSlots = computed(() =>
            detail.value ? (detail.value.availableSlots ?? computeAvailableSlots(detail.value.link)) : null,
        );

        const availabilityNotice = computed<{ tone: "warning" | "info" | "success"; text: string } | null>(() => {
            const d = detail.value;
            if (!d) return null;
            if (d.link.state === "COMPLETED") {
                return { tone: "success", text: t("This link has completed all allowed payments.") };
            }
            if (d.link.state === "CANCELLED") {
                return { tone: "info", text: t("This link was cancelled and no longer accepts payments.") };
            }
            if (d.link.state === "EXPIRED" || (d.link.expiresAt && new Date(d.link.expiresAt).getTime() <= Date.now())) {
                return { tone: "info", text: t("This link has expired and no longer accepts payments.") };
            }
            if (d.merchantStatus && d.merchantStatus !== "ACTIVE" && !(props.sandbox && d.merchantStatus === "PENDING")) {
                return { tone: "warning", text: `${t("This link cannot accept payments while merchant status is")} ${d.merchantStatus}.` };
            }
            if (d.application && d.application.status !== "ACTIVE") {
                return { tone: "warning", text: `${t("This link cannot accept payments while application status is")} ${d.application.status}.` };
            }
            if (d.wallet && d.wallet.status !== "ACTIVE") {
                return { tone: "warning", text: `${t("This link cannot accept payments while settlement wallet status is")} ${d.wallet.status}.` };
            }
            if (!d.link.infiniteUse && availableSlots.value === 0) {
                return d.attemptsSummary.unknown > 0
                    ? { tone: "warning", text: t("All slots are held by payments awaiting confirmation from the provider.") }
                    : { tone: "info", text: t("All slots are currently in use or completed.") };
            }
            return null;
        });

        const metrics = computed<MetricItem[]>(() => {
            const d = detail.value;
            if (!d) return [];
            const s = d.attemptsSummary;
            return [
                { key: "uses", label: t("Uses"), value: formatUses(d.link) },
                { key: "locks", label: t("Active locks"), value: String(d.link.activeLockedCount ?? 0) },
                { key: "slots", label: t("Available slots"), value: availableSlots.value === null ? "∞" : String(availableSlots.value) },
                { key: "succeeded", label: t("Succeeded"), value: String(s.succeeded), badgeTone: "success" },
                { key: "inProgress", label: t("In Progress"), value: String(s.inProgress), badgeTone: "info" },
                { key: "unknown", label: t("Unknown"), value: String(s.unknown), badgeTone: s.unknown > 0 ? "warning" : "neutral" },
                { key: "issues", label: t("Failed / Closed"), value: String(s.failed + s.cancelled + s.expired + s.blocked), badgeTone: "danger" },
            ];
        });

        const filteredAttempts = computed(() => {
            const list = detail.value?.attempts ?? [];
            const query = (attemptSearch.value ?? "").trim().toLowerCase();
            return list.filter((attempt) => {
                if (statusFilter.value !== "ALL" && attempt.status !== statusFilter.value) {
                    if (statusFilter.value === "REFUNDED" && attempt.status === "PARTIALLY_REFUNDED") {
                        // include partially refunded under refunded filter
                    } else {
                        return false;
                    }
                }
                if (!query) return true;
                return [
                    attempt.reference,
                    attempt.status,
                    attempt.canonicalError,
                    attempt.railCode,
                    attempt.railNameEn,
                    attempt.railNameAr,
                    attempt.providerReference,
                ]
                    .filter(Boolean)
                    .some((field) => String(field).toLowerCase().includes(query));
            });
        });

        const cancelLink = async () => {
            if (!detail.value || cancelling.value || !canCancel.value) return;
            cancelling.value = true;
            try {
                if (props.sandbox) {
                    await sandboxPost(`/links/${encodeURIComponent(detail.value.link.id)}/cancel`, {});
                } else {
                    await api.post(urlsMap.linkCancel(detail.value.link.id), {});
                }
                showSnackBar({ type: "success", message: t("Payment link cancelled") });
                await load();
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            } finally {
                cancelling.value = false;
            }
        };

        const showQr = async () => {
            if (!checkoutUrl.value) return;
            qrDataUrl.value = null;
            qrOpen.value = true;
            try {
                qrDataUrl.value = await QRCode.toDataURL(checkoutUrl.value, {
                    width: 320,
                    margin: 2,
                    errorCorrectionLevel: "M",
                });
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            }
        };

        const exportPdf = async () => {
            if (!detail.value || exporting.value) return;
            exporting.value = true;
            try {
                await exportPaymentLinkPdf(detail.value, {
                    sandbox: props.sandbox,
                    checkoutUrl: checkoutUrl.value,
                    locale: locale.value,
                    t,
                });
                showSnackBar({ type: "success", message: t("PDF exported") });
            } catch (e) {
                console.error("Payment link PDF export failed:", e);
                showSnackBar({ type: "error", message: t("Could not export PDF. Please try again.") });
            } finally {
                exporting.value = false;
            }
        };

        const splitPercent = computed(() => {
            const raw = detail.value?.link.splitRatioJson;
            if (!raw || typeof raw !== "object") return null;
            const share = (raw as Record<string, unknown>).platformShare ?? (raw as Record<string, unknown>).platform_share ?? (raw as Record<string, unknown>).share;
            return share !== undefined && share !== null ? `${Math.round(Number(share) * 100)}%` : null;
        });

        const attemptHeaders: TableHeader<LinkAttemptRecord>[] = [
            {
                key: "reference",
                label: "Reference",
                sortKey: "reference",
                Value: ({ row }) => <MonoRef value={row.reference} truncate={20} />,
            },
            {
                key: "status",
                label: "Status",
                sortKey: "status",
                Value: ({ row }) => (
                    <div class="d-flex flex-column ga-1">
                        <StatusBadge status={row.status} />
                        {row.substatus ? <span class="text-caption text-medium-emphasis">{row.substatus}</span> : null}
                        {row.canonicalError ? <MetaPill label={row.canonicalError} tone="danger" /> : null}
                    </div>
                ),
            },
            {
                key: "railCode",
                label: "Rail",
                value: (row) => railDisplayName(row, locale.value === "ar"),
            },
            {
                key: "provider",
                label: "Provider",
                Value: ({ row }) =>
                    row.providerSource || row.providerEnvironment ? (
                        <PgProviderBadge
                            providerSource={row.providerSource ?? undefined}
                            providerEnvironment={row.providerEnvironment ?? undefined}
                            executionPlane={props.sandbox ? "SANDBOX" : "LIVE"}
                            showEnvironment={false}
                            showPlane={false}
                            size="sm"
                        />
                    ) : (
                        <span>—</span>
                    ),
            },
            {
                key: "totalChargedAmount",
                label: "Amount",
                Value: ({ row }) => <MoneyDisplay amount={attemptAmountOf(row)} currency={row.currency} size="sm" />,
            },
            {
                key: "platformCommissionAmount",
                label: "Commission",
                Value: ({ row }) =>
                    row.platformCommissionAmount ? (
                        <MoneyDisplay amount={row.platformCommissionAmount} currency={row.currency} size="sm" />
                    ) : (
                        <span>—</span>
                    ),
            },
            {
                key: "netMerchantAmount",
                label: "Net",
                Value: ({ row }) =>
                    row.netMerchantAmount ? (
                        <MoneyDisplay amount={row.netMerchantAmount} currency={row.currency} size="sm" />
                    ) : (
                        <span>—</span>
                    ),
            },
            {
                key: "providerReference",
                label: "Provider Ref",
                Value: ({ row }) => (row.providerReference ? <MonoRef value={row.providerReference} truncate={16} /> : <span>—</span>),
            },
            { key: "createdAt", label: "Created At", value: (row) => formatTimestamp(row.createdAt, locale.value) },
            { key: "terminalAt", label: "Completed At", value: (row) => formatTimestamp(row.terminalAt, locale.value) },
            {
                key: "actions",
                label: "Actions",
                Value: ({ row }) => (
                    <div class="d-flex ga-1">
                        <PgButton
                            size="small"
                            variant="tonal"
                            onClick={() =>
                                void router.push(
                                    props.sandbox
                                        ? `/portal/sandbox/payments/${row.id}`
                                        : { name: "PaymentDetail", params: { id: row.id } },
                                )
                            }
                        >
                            {t("Open")}
                        </PgButton>
                        {!props.sandbox ? (
                            <PgButton size="small" variant="text" onClick={() => (selectedAttempt.value = row)}>
                                {t("Inspect")}
                            </PgButton>
                        ) : null}
                    </div>
                ),
            },
        ];

        const parentPath = props.sandbox ? "/portal/sandbox/links" : "/portal/links";
        const parentLabel = props.sandbox ? t("Sandbox Checkout Links") : t("Payment Links");

        return () => (
            <ScreenContainer>
                <PgStack gap="lg">
                    <PageHeader
                        title={detail.value?.link.title || (props.sandbox ? t("Sandbox Link") : t("Payment Link"))}
                        subtitle={detail.value?.link.key ?? linkId()}
                        badge={props.sandbox ? "SANDBOX" : "LIVE"}
                        badgeTone={props.sandbox ? "warning" : "info"}
                        breadcrumbs={[{ label: parentLabel, to: parentPath }, { label: detail.value?.link.key ?? linkId() }]}
                    >
                        <div class="d-flex flex-wrap ga-2">
                            <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={() => void load()}>
                                {t("Refresh")}
                            </PgButton>
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-file-download-outline"
                                loading={exporting.value}
                                disabled={!detail.value}
                                onClick={() => void exportPdf()}
                            >
                                {t("Export PDF")}
                            </PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-qrcode" disabled={!checkoutUrl.value} onClick={() => void showQr()}>
                                {t("Generate QR")}
                            </PgButton>
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-content-copy"
                                disabled={!checkoutUrl.value}
                                onClick={() => {
                                    copyToClipboard(checkoutUrl.value);
                                    showSnackBar({ type: "success", message: t("Copied") });
                                }}
                            >
                                {t("Copy checkout URL")}
                            </PgButton>
                            <PgButton
                                color="primary"
                                prependIcon="mdi-open-in-new"
                                disabled={!checkoutUrl.value}
                                onClick={() => window.open(checkoutUrl.value, "_blank", "noopener")}
                            >
                                {t("Open checkout")}
                            </PgButton>
                            {canCancel.value && (
                                <PgButton
                                    variant="outlined"
                                    color="error"
                                    prependIcon="mdi-cancel"
                                    loading={cancelling.value}
                                    onClick={() => void cancelLink()}
                                >
                                    {t("Cancel link")}
                                </PgButton>
                            )}
                        </div>
                    </PageHeader>

                    {props.sandbox && <SandboxBanner />}
                    {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}

                    <StateView loading={loading.value} minHeight="220px">
                        {detail.value ? (
                            <PgStack gap="md">
                                {availabilityNotice.value && (
                                    <PgAlert tone={availabilityNotice.value.tone}>{availabilityNotice.value.text}</PgAlert>
                                )}

                                <PgMetricStrip items={metrics.value} />

                                <SurfaceCard title={t("Link details")}>
                                    <DescriptionList
                                        columns={2}
                                        items={[
                                            { label: t("Link Key"), value: <MonoRef value={detail.value.link.key} /> },
                                            { label: t("Status"), value: <StatusBadge status={detail.value.link.state} /> },
                                            {
                                                label: t("Amount"),
                                                value: <MoneyDisplay amount={detail.value.link.amount} currency={detail.value.link.currency} size="sm" />,
                                            },
                                            {
                                                label: t("Fee Bearer"),
                                                value: splitPercent.value
                                                    ? `${detail.value.link.feeBearer.replaceAll("_", " ")} (${splitPercent.value})`
                                                    : detail.value.link.feeBearer.replaceAll("_", " "),
                                            },
                                            { label: t("Uses"), value: formatUses(detail.value.link) },
                                            { label: t("Infinite Use"), value: detail.value.link.infiniteUse ? t("Yes") : t("No") },
                                            { label: t("Active locks"), value: String(detail.value.link.activeLockedCount ?? 0) },
                                            { label: t("Available slots"), value: availableSlots.value === null ? "∞" : String(availableSlots.value) },
                                            { label: t("Expiry"), value: formatTimestamp(detail.value.link.expiresAt, locale.value) },
                                            { label: t("Redirect URL"), value: detail.value.link.redirectUrl ?? "—" },
                                            {
                                                label: t("Allowed Rails"),
                                                value: detail.value.link.railWhitelist?.length
                                                    ? detail.value.link.railWhitelist.join(", ")
                                                    : t("All"),
                                            },
                                            { label: t("Checkout URL"), value: checkoutUrl.value ? <MonoRef value={checkoutUrl.value} truncate={36} /> : "—" },
                                            { label: t("Created At"), value: formatTimestamp(detail.value.link.createdAt, locale.value) },
                                            { label: t("Updated At"), value: formatTimestamp(detail.value.link.updatedAt, locale.value) },
                                        ]}
                                    />
                                    {detail.value.link.description ? (
                                        <p class="text-body-2 text-medium-emphasis mt-3">{detail.value.link.description}</p>
                                    ) : null}
                                </SurfaceCard>

                                <SurfaceCard title={t("Application & settlement wallet")}>
                                    <DescriptionList
                                        columns={2}
                                        items={[
                                            {
                                                label: t("Application"),
                                                value: detail.value.application ? (
                                                    <PgButton
                                                        size="small"
                                                        variant="text"
                                                        onClick={() =>
                                                            void router.push(
                                                                props.sandbox
                                                                    ? `/portal/sandbox/applications/${detail.value!.application!.id}`
                                                                    : { name: "ApplicationDetail", params: { id: detail.value!.application!.id } },
                                                            )
                                                        }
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
                                                        onClick={() =>
                                                            void router.push(
                                                                props.sandbox
                                                                    ? `/portal/sandbox/wallets/${detail.value!.wallet!.id}`
                                                                    : { name: "WalletDetail", params: { id: detail.value!.wallet!.id } },
                                                            )
                                                        }
                                                    >
                                                        {`${detail.value.wallet.name || detail.value.wallet.id.slice(0, 8)} (${detail.value.wallet.currency ?? detail.value.link.currency})`}
                                                    </PgButton>
                                                ) : "—",
                                            },
                                            {
                                                label: t("Settlement wallet status"),
                                                value: detail.value.wallet ? <StatusBadge status={detail.value.wallet.status} /> : "—",
                                            },
                                            {
                                                label: t("Merchant status"),
                                                value: detail.value.merchantStatus ? <StatusBadge status={detail.value.merchantStatus} /> : "—",
                                            },
                                        ]}
                                    />
                                </SurfaceCard>

                                <div class="d-flex flex-wrap align-center justify-space-between ga-3">
                                    <PgAutocomplete
                                        items={ATTEMPT_STATUS_FILTERS.map((code) => ({
                                            title: code === "ALL" ? t("All statuses") : code.replaceAll("_", " "),
                                            value: code,
                                        }))}
                                        modelValue={statusFilter.value}
                                        onUpdate:modelValue={(value: string) => (statusFilter.value = value || "ALL")}
                                        hideDetails
                                        style={{ minWidth: "210px" }}
                                    />
                                    <PgButton
                                        variant="outlined"
                                        prependIcon="mdi-file-download-outline"
                                        loading={exporting.value}
                                        onClick={() => void exportPdf()}
                                    >
                                        {t("Export attempts & details (PDF)")}
                                    </PgButton>
                                </div>

                                {detail.value.attempts.length === 0 ? (
                                    <EmptyState title={t("No payment attempts yet")} />
                                ) : (
                                    <DataTable
                                        title={`${t("Payment attempts")} (${filteredAttempts.value.length})`}
                                        data={filteredAttempts.value}
                                        headers={attemptHeaders}
                                        loading={false}
                                        showNumber={true}
                                        xlsx={false}
                                        noElevation={true}
                                        numberOfItemsPerPage={25}
                                        searchValue={attemptSearch.value}
                                        setSearchValue={(value) => (attemptSearch.value = value)}
                                    />
                                )}
                            </PgStack>
                        ) : null}
                    </StateView>
                </PgStack>

                <FormModal
                    modelValue={qrOpen.value}
                    onUpdate:modelValue={(value: any) => (qrOpen.value = Boolean(value))}
                    title={t("QR Code")}
                    size="sm"
                >
                    {qrDataUrl.value ? (
                        <img src={qrDataUrl.value} alt="qr" width="280" height="280" />
                    ) : (
                        <StateView loading={true} minHeight="200px" />
                    )}
                    {checkoutUrl.value && <MonoRef value={checkoutUrl.value} />}
                </FormModal>

                <PgDialog
                    modelValue={Boolean(selectedAttempt.value)}
                    onUpdate:modelValue={(value: boolean) => {
                        if (!value) selectedAttempt.value = null;
                    }}
                    title={t("Payment attempt details")}
                    subtitle={selectedAttempt.value?.reference ?? ""}
                    size="md"
                    v-slots={{
                        footer: () => (
                            <PgButton variant="text" onClick={() => (selectedAttempt.value = null)}>
                                {t("Close")}
                            </PgButton>
                        ),
                    }}
                >
                    {selectedAttempt.value && (
                        <DescriptionList
                            columns={2}
                            items={[
                                { label: t("Reference"), value: <MonoRef value={selectedAttempt.value.reference} /> },
                                { label: t("Status"), value: <StatusBadge status={selectedAttempt.value.status} /> },
                                { label: t("Substatus"), value: selectedAttempt.value.substatus ?? "—" },
                                { label: t("Outcome code"), value: selectedAttempt.value.canonicalError ?? "—" },
                                { label: t("Rail"), value: railDisplayName(selectedAttempt.value, locale.value === "ar") },
                                { label: t("Mode"), value: selectedAttempt.value.mode ?? "—" },
                                {
                                    label: t("Amount"),
                                    value: (
                                        <MoneyDisplay
                                            amount={attemptAmountOf(selectedAttempt.value)}
                                            currency={selectedAttempt.value.currency}
                                            size="sm"
                                        />
                                    ),
                                },
                                {
                                    label: t("Commission"),
                                    value: selectedAttempt.value.platformCommissionAmount ? (
                                        <MoneyDisplay
                                            amount={selectedAttempt.value.platformCommissionAmount}
                                            currency={selectedAttempt.value.currency}
                                            size="sm"
                                        />
                                    ) : (
                                        "—"
                                    ),
                                },
                                {
                                    label: t("Net"),
                                    value: selectedAttempt.value.netMerchantAmount ? (
                                        <MoneyDisplay
                                            amount={selectedAttempt.value.netMerchantAmount}
                                            currency={selectedAttempt.value.currency}
                                            size="sm"
                                        />
                                    ) : (
                                        "—"
                                    ),
                                },
                                {
                                    label: t("Provider Ref"),
                                    value: selectedAttempt.value.providerReference ? (
                                        <MonoRef value={selectedAttempt.value.providerReference} />
                                    ) : (
                                        "—"
                                    ),
                                },
                                { label: t("Created At"), value: formatTimestamp(selectedAttempt.value.createdAt, locale.value) },
                                { label: t("Completed At"), value: formatTimestamp(selectedAttempt.value.terminalAt, locale.value) },
                            ]}
                        />
                    )}
                </PgDialog>
            </ScreenContainer>
        );
    },
    {
        props: ["sandbox"],
    },
);

export default PaymentLinkDetailView;
