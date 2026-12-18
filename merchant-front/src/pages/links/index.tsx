import { buildCheckoutUrl } from "@/utils/security/checkoutUrl";
import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAutocomplete, PgButton, PgTextField, PgStack} from "@pg/ui";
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
    const { t } = useLocale();
    const rows = ref<PaymentLink[]>([]);
    const applications = ref<Array<{ id: string; name: string }>>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const search = ref<string | null>(null);

    const createOpen = ref(false);
    const form = ref({
        title: "",
        description: "",
        applicationId: "",
        amount: "",
        currency: "LYD",
        feeBearer: "PAYER_SURCHARGE",
        maxUses: 1,
        expiresAt: "",
        allowedRails: "",
    });
    const actionLoading = ref(false);
    const formError = ref("");

    const qrOpen = ref(false);
    const qrDataUrl = ref<string | null>(null);
    const qrLink = ref<PaymentLink | null>(null);

    const attemptsOpen = ref(false);
    const attempts = ref<Attempt[]>([]);
    const attemptsLoading = ref(false);

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            const [response, appsResponse] = await Promise.all([
                api.get(urlsMap.linksList, {
                    params: { search: search.value || undefined },
                }),
                api.get(urlsMap.applicationsList).catch(() => null),
            ]);
            const payload = response.data?.data ?? response.data ?? {};
            rows.value = payload.links ?? payload.rows ?? payload.items ?? [];
            const appsPayload = appsResponse?.data?.data ?? appsResponse?.data ?? {};
            const appsList = appsPayload.applications ?? appsPayload.rows ?? appsPayload.items ?? [];
            applications.value = appsList.map((a: any) => ({ id: a.id, name: a.name }));
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            rows.value = [];
        } finally {
            loading.value = false;
        }
    };

    void load();

    // The checkout URL is keyed by the public link key only. The list DTO always returns `key`;
    // falling back to the internal UUID would produce a checkout URL that cannot resolve.
    const linkKeyOf = (row: PaymentLink) => row.key ?? row.linkKey ?? "";

    const checkoutUrl = (link: PaymentLink) => {
        const key = linkKeyOf(link);
        return key ? buildCheckoutUrl(key, import.meta.env.VITE_CHECKOUT_BASE_URL, location.origin) : "";
    };

    const createLink = async () => {
        actionLoading.value = true;
        formError.value = "";
        try {
            const allowedRails = form.value.allowedRails
                .split(",")
                .map((entry) => entry.trim())
                .filter((entry) => !!entry);
            await api.post(urlsMap.linksList, {
                title: form.value.title.trim(),
                ...(form.value.description.trim() ? { description: form.value.description.trim() } : {}),
                ...(form.value.applicationId ? { applicationId: form.value.applicationId } : {}),
                amount: form.value.amount.trim(),
                currency: form.value.currency.toUpperCase(),
                feeBearer: form.value.feeBearer,
                maxUses: Number(form.value.maxUses) || 1,
                ...(form.value.expiresAt.trim() ? { expiresAt: (() => { const raw = form.value.expiresAt.trim(); const date = new Date(raw); return raw.length <= 16 && !Number.isNaN(date.getTime()) ? date.toISOString() : raw; })() } : {}),
                ...(allowedRails.length ? { allowedRails } : {}),
            });
            createOpen.value = false;
            showSnackBar({ type: "success", message: t("Created") });
            await load();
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
            await load();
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
            Value: ({ row }: { row: PaymentLink }) => <MonoRef value={linkCode(row)} truncate={18} />,
        },
        { key: "title", label: "Title", value: (row) => row.title ?? row.description ?? "-" },
        {
            key: "amount",
            label: "Amount",
            Value: ({ row }: { row: PaymentLink }) => (
                <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />
            ),
        },
        {
            key: "useCount",
            label: "Use Count",
            value: (row) => {
                const limit = row.maxUses ?? (row.infiniteUse ? "∞" : "—");
                return `${row.confirmedCount ?? row.useCount}/${limit}`;
            },
        },
        {
            key: "status",
            label: "Status",
            Value: ({ row }: { row: PaymentLink }) => (
                <StatusBadge
                    status={linkState(row)}
                    toneOverride={linkState(row) === "ACTIVE" || linkState(row) === "PENDING" ? "success" : "warning"}
                />
            ),
        },
        { key: "expiresAt", label: "Expiry", value: (row) => row.expiresAt ?? "-" },
        {
            key: "allowedRails",
            label: "Allowed Rails",
            value: (row) => {
                const rails = row.allowedRails ?? row.railWhitelist;
                return rails?.length ? rails.join(", ") : t("All");
            },
        },
        { key: "createdAt", label: "Created At", value: (row) => row.createdAt },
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
                                    currency: "LYD",
                                    feeBearer: "PAYER_SURCHARGE",
                                    maxUses: 1,
                                    expiresAt: "",
                                    allowedRails: "",
                                };
                                formError.value = "";
                                createOpen.value = true;
                            }}
                        >
                            {t("Create")}
                        </PgButton>
                </PageHeader>

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <DataTable
                        title={t("Payment Links")}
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
                    <FormField label={t("Application")}>
                        <PgAutocomplete
                            items={applications.value.map((app) => ({ title: app.name, value: app.id }))}
                            modelValue={form.value.applicationId || null}
                            onUpdate:modelValue={(v: string | null) => (form.value.applicationId = v ?? "")}
                            clearable
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Amount")} required style={{ minWidth: "170px" }}>
                        <PgTextField
                            modelValue={form.value.amount}
                            onUpdate:modelValue={(v: string) => (form.value.amount = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Currency")} required style={{ minWidth: "130px" }}>
                        <PgTextField
                            modelValue={form.value.currency}
                            onUpdate:modelValue={(v: string) => (form.value.currency = v.toUpperCase())}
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
                            onUpdate:modelValue={(v: any) => (form.value.maxUses = Number(v))}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Expiry")} style={{ minWidth: "200px" }}>
                        <PgTextField
                            modelValue={form.value.expiresAt}
                            onUpdate:modelValue={(v: string) => (form.value.expiresAt = v)}
                            hideDetails
                        />
                    </FormField>
                </SectionFields>
                <SectionFields title={t("Settings")}>
                    <FormField label={t("Allowed Rails")} hint={t("Comma separated, empty means all rails.")}>
                        <PgTextField
                            modelValue={form.value.allowedRails}
                            onUpdate:modelValue={(v: string) => (form.value.allowedRails = v)}
                            hideDetails
                        />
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
