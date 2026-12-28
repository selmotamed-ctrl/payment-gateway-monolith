import { useLinkOptions, type LinkApplication } from "@/features/links/useLinkOptions";
import { LinkInspectDialog } from "@/features/links/LinkInspectDialog";
import { exportPaymentLinkPdf } from "@/features/links/linkPdfExport";
import { normalizeLinkDetailPayload, type LinkAttemptRecord } from "@/features/links/linkTypes";
import { buildCheckoutUrl } from "@/utils/security/checkoutUrl";
import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {PgApiAutocomplete, PgAutocomplete, PgButton, PgCheckbox, PgTextField, PgStack} from "@pg/ui";
import QRCode from "qrcode";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {StateView} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import {TableRowActions} from "@pg/ui";
import type { TableHeader } from "@pg/ui";
import {SectionFields} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { copyToClipboard } from "@/utils/common";

import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {MonoRef} from "@pg/ui";
type PaymentLink = {
    id: string;
    key?: string;
    linkKey?: string;
    title?: string;
    description: string | null;
    amount: string;
    currency: string;
    feeBearer?: string;
    infiniteUse?: boolean;
    maxUses?: number | null;
    useCount: number;
    confirmedCount?: number;
    activeLockedCount?: number;
    state?: string;
    status?: string;
    expiresAt: string | null;
    redirectUrl?: string | null;
    allowedRails?: string[] | null;
    railWhitelist?: string[] | null;
    applicationId: string;
    createdAt: string;
};

type Attempt = {
    id: string;
    reference: string;
    railCode: string;
    status: string;
    amount: string;
    currency: string;
    otpAttempts: number;
    createdAt: string;
    updatedAt: string;
};

const FEE_BEARERS = ["PAYER_SURCHARGE", "MERCHANT_ABSORBS", "SPLIT"] as const;

const LinksPage = dc(() => {
    const { t, current } = useLocale();
    const route = useRoute();
    const router = useRouter();
    const refreshKey = ref(0);
    const applications = ref<LinkApplication[]>([]);

    const createOpen = ref(false);
    const form = ref({
        title: "",
        description: "",
        applicationId: "",
        amount: "",
        feeBearer: "PAYER_SURCHARGE",
        maxUses: 1,
        infiniteUse: false,
        expiresAt: "",
        redirectUrl: "",
        allowedRails: [] as string[],
    });
    const { currency, fetchRails, linkOptions } = useLinkOptions(form, applications, false);
    const actionLoading = ref(false);
    const formError = ref("");

    const qrOpen = ref(false);
    const qrDataUrl = ref<string | null>(null);
    const qrLink = ref<PaymentLink | null>(null);

    const inspectOpen = ref(false);
    const inspectLinkId = ref<string | null>(null);

    const attemptsOpen = ref(false);
    const attempts = ref<Attempt[]>([]);
    const attemptsLoading = ref(false);

    const loadApplications = async () => {
        try {
            const appsResponse = await api.get(urlsMap.applicationsList, { params: { pageSize: 200 } });
            const appsPayload = appsResponse?.data?.data ?? appsResponse?.data ?? {};
            applications.value = appsPayload.applications ?? appsPayload.rows ?? appsPayload.items ?? [];
        } catch {
            applications.value = [];
        }
        const queryAppId = typeof route.query.applicationId === "string" ? route.query.applicationId : "";
        if (route.query.create === "1") {
            form.value = {
                title: "",
                description: "",
                applicationId: queryAppId || applications.value[0]?.id || "",
                amount: "",
                feeBearer: "PAYER_SURCHARGE",
                maxUses: 1,
                infiniteUse: false,
                expiresAt: "",
                redirectUrl: "",
                allowedRails: [] as string[],
            };
            formError.value = "";
            createOpen.value = true;
        }
    };

    void loadApplications();

    // The checkout URL is keyed by the public link key only. The list DTO always returns `key`;
    // falling back to the internal UUID would produce a checkout URL that cannot resolve.
    const linkKeyOf = (row: PaymentLink) => row.key ?? row.linkKey ?? "";

    const checkoutUrl = (link: PaymentLink) => {
        const key = linkKeyOf(link);
        return key ? buildCheckoutUrl(key) : "";
    };

    const createLink = async () => {
        actionLoading.value = true;
        formError.value = "";
        try {
            await api.post(urlsMap.linksList, {
                title: form.value.title.trim(),
                ...(form.value.description.trim() ? { description: form.value.description.trim() } : {}),
                ...linkOptions(),
                amount: form.value.amount.trim(),
                feeBearer: form.value.feeBearer,
                ...(form.value.infiniteUse
                    ? { infiniteUse: true }
                    : { infiniteUse: false, maxUses: Number(form.value.maxUses) || 1 }),
                ...(form.value.redirectUrl.trim()
                    ? { redirectUrl: form.value.redirectUrl.trim() }
                    : {}),
            });
            createOpen.value = false;
            showSnackBar({ type: "success", message: t("Created") });
            refreshKey.value += 1;
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            actionLoading.value = false;
        }
    };

    const showQr = async (link: PaymentLink) => {
        const url = checkoutUrl(link);
        if (!url) {
            showSnackBar({ type: "error", message: t("This link has no public key yet.") });
            return;
        }
        qrLink.value = link;
        qrDataUrl.value = null;
        qrOpen.value = true;
        try {
            qrDataUrl.value = await QRCode.toDataURL(url, {
                width: 320,
                margin: 2,
                errorCorrectionLevel: "M",
            });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
    };

    const openInspect = (link: PaymentLink) => {
        inspectLinkId.value = link.id;
        inspectOpen.value = true;
    };

    const exportPdf = async (link: PaymentLink) => {
        try {
            const [linkRes, attemptsRes] = await Promise.all([
                api.get(urlsMap.linkDetail(link.id)),
                api.get(urlsMap.linkAttempts(link.id)),
            ]);
            const linkData = linkRes.data?.data ?? linkRes.data ?? {};
            const attemptsData = attemptsRes.data?.data ?? attemptsRes.data ?? {};
            const attemptsList = (attemptsData.attempts ?? attemptsData.rows ?? attemptsData.items ?? []) as LinkAttemptRecord[];
            const detail = normalizeLinkDetailPayload(linkData, attemptsList);
            await exportPaymentLinkPdf(detail, {
                sandbox: false,
                checkoutUrl: checkoutUrl(link),
                locale: current.value === "ar" ? "ar" : "en",
                t,
            });
            showSnackBar({ type: "success", message: t("PDF exported") });
        } catch (e) {
            console.error("Payment link PDF export failed:", e);
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) || t("Could not export PDF. Please try again.") });
        }
    };

    const openAttempts = async (link: PaymentLink) => {
        attemptsOpen.value = true;
        attemptsLoading.value = true;
        attempts.value = [];
        try {
            const response = await api.get(urlsMap.linkAttempts(link.id));
            const payload = response.data?.data ?? response.data ?? {};
            attempts.value = payload.attempts ?? payload.rows ?? payload.items ?? [];
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            attemptsLoading.value = false;
        }
    };

    const cancelLink = async (link: PaymentLink) => {
        try {
            await api.post(urlsMap.linkCancel(link.id), {});
            showSnackBar({ type: "success", message: t("Cancel") });
            refreshKey.value += 1;
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
    };

    const linkCode = (row: PaymentLink) => linkKeyOf(row) || "—";
    const linkState = (row: PaymentLink) => row.state ?? row.status ?? "PENDING";
    const canCancelLink = (row: PaymentLink) =>
        !["CANCELLED", "EXPIRED", "COMPLETED"].includes(linkState(row));

    const headers: TableHeader<PaymentLink>[] = [
        {
            key: "linkKey",
            label: "Link Key",
            sortKey: "linkKey",
            value: (row) => linkCode(row),
            Value: ({ row }: { row: PaymentLink }) =>
                row.id ? (
                    <PgButton size="small" variant="text" onClick={() => void router.push(`/portal/links/${encodeURIComponent(row.id)}`)}>
                        <span class="pg-mono" dir="ltr">{linkCode(row)}</span>
                    </PgButton>
                ) : (
                    <MonoRef value={linkCode(row)} truncate={18} />
                ),
        },
        { key: "title", label: "Title", value: (row) => row.title ?? row.description ?? "-" },
        {
            key: "applicationId",
            label: "Application",
            value: (row) => applications.value.find((a) => a.id === row.applicationId)?.name ?? row.applicationId,
            Value: ({ row }: { row: PaymentLink }) =>
                row.applicationId ? (
                    <PgButton
                        size="small"
                        variant="text"
                        onClick={() => void router.push({ name: "ApplicationDetail", params: { id: row.applicationId } })}
                    >
                        {applications.value.find((a) => a.id === row.applicationId)?.name ?? `${row.applicationId.slice(0, 8)}…`}
                    </PgButton>
                ) : (
                    <>—</>
                ),
        },
        {
            key: "amount",
            label: "Amount",
            sortKey: "amount",
            value: (row) => row.amount,
            Value: ({ row }: { row: PaymentLink }) => (
                <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />
            ),
        },
        {
            key: "useCount",
            label: "Use Count",
            sortKey: "useCount",
            value: (row) => {
                const limit = row.infiniteUse ? "∞" : String(row.useCount ?? row.maxUses ?? 1);
                return `${row.confirmedCount ?? 0}/${limit}`;
            },
        },
        {
            key: "status",
            label: "Status",
            sortKey: "status",
            Value: ({ row }: { row: PaymentLink }) => (
                <StatusBadge
                    status={linkState(row)}
                    toneOverride={linkState(row) === "ACTIVE" || linkState(row) === "PENDING" ? "success" : "warning"}
                />
            ),
        },
        { key: "expiresAt", label: "Expiry", sortKey: "expiresAt", value: (row) => row.expiresAt ?? "-" },
        {
            key: "allowedRails",
            label: "Allowed Rails",
            value: (row) => {
                const rails = row.allowedRails ?? row.railWhitelist;
                return rails?.length ? rails.join(", ") : t("All");
            },
        },
        { key: "createdAt", label: "Created At", sortKey: "createdAt", value: (row) => row.createdAt },
        {
            key: "actions",
            label: "Actions Column",
            Value: ({ row }: { row: PaymentLink }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Copy"),
                        icon: "mdi-content-copy",
                        disabled: !linkKeyOf(row),
                        onClick: () => {
                            const url = checkoutUrl(row);
                            if (!url) {
                                showSnackBar({ type: "error", message: t("This link has no public key yet.") });
                                return;
                            }
                            copyToClipboard(url);
                            showSnackBar({ type: "success", message: t("Copied") });
                        },
                    }}
                    items={[
                        {
                            key: "inspect",
                            label: t("Inspect link"),
                            icon: "mdi-text-search",
                            onClick: () => openInspect(row),
                        },
                        {
                            key: "detail",
                            label: t("Open full details"),
                            icon: "mdi-open-in-new",
                            onClick: () => void router.push(`/portal/links/${encodeURIComponent(row.id)}`),
                        },
                        {
                            key: "qr",
                            label: t("Generate QR"),
                            icon: "mdi-qrcode",
                            disabled: !linkKeyOf(row),
                            onClick: () => void showQr(row),
                        },
                        {
                            key: "attempts",
                            label: t("Attempts Inspector"),
                            icon: "mdi-history",
                            onClick: () => void openAttempts(row),
                        },
                        {
                            key: "pdf",
                            label: t("Export PDF"),
                            icon: "mdi-file-download-outline",
                            onClick: () => void exportPdf(row),
                        },
                        {
                            key: "cancel",
                            label: t("Cancel"),
                            icon: "mdi-cancel",
                            danger: true,
                            disabled: !canCancelLink(row),
                            dividerBefore: true,
                            onClick: () => void cancelLink(row),
                        },
                    ]}
                />
            ),
        },
    ];

    const attemptHeaders: TableHeader<Attempt>[] = [
        {
            key: "reference",
            label: "Reference",
            Value: ({ row }: { row: Attempt }) => <MonoRef value={row.reference} truncate={18} />,
        },
        { key: "railCode", label: "Rail Code", value: (row) => row.railCode },
        {
            key: "status",
            label: "Status",
            Value: ({ row }: { row: Attempt }) => <StatusBadge status={row.status} />,
        },
        {
            key: "amount",
            label: "Amount",
            Value: ({ row }: { row: Attempt }) => (
                <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />
            ),
        },
        { key: "otpAttempts", label: "Attempts", value: (row) => String(row.otpAttempts ?? 0) },
        { key: "createdAt", label: "Created At", value: (row) => row.createdAt },
        { key: "updatedAt", label: "Updated At", value: (row) => row.updatedAt },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Payment Links")} subtitle={t("Create, track, and expire customer payment links.")}>
                        <PgButton
                            variant="tonal"
                            onClick={() => {
                                form.value = {
                                    title: "",
                                    description: "",
                                    applicationId: applications.value[0]?.id ?? "",
                                    amount: "",
                                    feeBearer: "PAYER_SURCHARGE",
                                    maxUses: 1,
                                    infiniteUse: false,
                                    expiresAt: "",
                                    redirectUrl: "",
                                    allowedRails: [] as string[],
                                };
                                formError.value = "";
                                createOpen.value = true;
                            }}
                        >
                            {t("Create")}
                        </PgButton>
                </PageHeader>

                {/* Server-driven via tableRegistry.Links */}
                <DataTable
                    title={t("Payment Links")}
                    data={[]}
                    headers={headers}
                    loading={false}
                    showNumber={true}
                    xlsx={true}
                    noElevation={true}
                    refreshKey={refreshKey.value}
                />
            </PgStack>

            <FormModal
                modelValue={createOpen.value}
                onUpdate:modelValue={(v: any) => (createOpen.value = v)}
                title={t("Payment Link")}
                size="md"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={t("Create")}
                onSubmit={() => void createLink()}
            >
                <SectionFields title={t("Payment Link")}>
                    <FormField label={t("Title")} required>
                        <PgTextField
                            modelValue={form.value.title}
                            onUpdate:modelValue={(v: string) => (form.value.title = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Description")}>
                        <PgTextField
                            modelValue={form.value.description}
                            onUpdate:modelValue={(v: string) => (form.value.description = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Application")} required>
                        <PgAutocomplete
                            items={applications.value.map((app) => ({ title: app.name, value: app.id }))}
                            modelValue={form.value.applicationId || null}
                            onUpdate:modelValue={(v: string | null) => (form.value.applicationId = v ?? "")}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Amount")} required style={{ minWidth: "170px" }}>
                        <PgTextField
                            suffix={currency.value} inputmode="decimal" modelValue={form.value.amount}
                            onUpdate:modelValue={(v: string) => (form.value.amount = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Fee Bearer")} style={{ minWidth: "180px" }}>
                        <PgAutocomplete
                            items={[...FEE_BEARERS]}
                            modelValue={form.value.feeBearer}
                            onUpdate:modelValue={(v: string) => (form.value.feeBearer = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Max Uses")} style={{ minWidth: "140px" }}>
                        <PgTextField
                            type="number"
                            modelValue={form.value.maxUses}
                            disabled={form.value.infiniteUse}
                            onUpdate:modelValue={(v: any) => (form.value.maxUses = Number(v))}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Infinite Use")}>
                        <PgCheckbox
                            modelValue={form.value.infiniteUse}
                            onUpdate:modelValue={(v: boolean) => (form.value.infiniteUse = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Expires at (optional)")} hint={t("Use local time. Leave blank for no expiration.")}>
                        <PgTextField type="datetime-local" clearable hideDetails
                            modelValue={form.value.expiresAt}
                            onUpdate:modelValue={(v: string) => (form.value.expiresAt = v)} />
                    </FormField>
                </SectionFields>
                <SectionFields title={t("Settings")}>
                    <FormField
                        label={t("Redirect URL (optional)")}
                        hint={t("Must match a host on the application's redirect domain allowlist. Leave blank for no redirect.")}
                    >
                        <PgTextField
                            clearable
                            placeholder="https://shop.example/return"
                            modelValue={form.value.redirectUrl}
                            onUpdate:modelValue={(v: string) => (form.value.redirectUrl = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Allowed Rails")} hint={t("Leave blank to use all rails allowed by the application.")}>
                        <PgApiAutocomplete multiple clearable hideDetails itemTitle="title" itemValue="value"
                            sourceKey={form.value.applicationId} disabled={!form.value.applicationId}
                            fetcher={fetchRails} modelValue={form.value.allowedRails}
                            onUpdate:modelValue={(v: string[]) => (form.value.allowedRails = v ?? [])} />
                    </FormField>
                </SectionFields>
            </FormModal>

            <FormModal
                modelValue={qrOpen.value}
                onUpdate:modelValue={(v: any) => (qrOpen.value = v)}
                title={t("QR Code")}
                size="sm"
            >
                {qrDataUrl.value ? (
                    <img src={qrDataUrl.value} alt="qr" width={"280px"} height={"280px"} />
                ) : (
                    <StateView loading={true} minHeight="200px" />
                )}
                {qrLink.value && <MonoRef value={checkoutUrl(qrLink.value)} />}
            </FormModal>

            <LinkInspectDialog
                modelValue={inspectOpen.value}
                linkId={inspectLinkId.value}
                sandbox={false}
                onUpdate:modelValue={(v: boolean) => (inspectOpen.value = v)}
            />

            <FormModal
                modelValue={attemptsOpen.value}
                onUpdate:modelValue={(v: any) => (attemptsOpen.value = v)}
                title={t("Attempts Inspector")}
                size="lg"
            >
                {attemptsLoading.value ? (
                    <StateView loading={true} />
                ) : (
                    <DataTable
                        title={t("Attempts")}
                        data={attempts.value}
                        headers={attemptHeaders}
                        loading={false}
                        showNumber={true}
                        xlsx={false}
                        noElevation={true}
                    />
                )}
            </FormModal>
        </ScreenContainer>
    );
});

export default LinksPage;
