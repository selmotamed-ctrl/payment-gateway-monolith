import { dc } from "@/utils/dc";
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    EmptyState,
    FormField,
    FormModal,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgButton,
    PgMetricStrip,
    PgPage as ScreenContainer,
    PgStack,
    PgTextField,
    PgTextarea,
    SectionFields,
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

type Tab = "OVERVIEW" | "LINKS" | "PAYMENTS";

type ApplicationDetail = {
    id: string;
    name: string;
    businessUseDescription?: string | null;
    expectedMonthlyVolume?: string | null;
    currency?: string | null;
    assignedWalletId: string;
    railWhitelist?: string[] | null;
    redirectDomainAllowlist?: string[] | null;
    status: string;
    pendingChange?: boolean;
    pendingApprovalId?: string | null;
    pendingApprovalReason?: string | null;
    createdAt?: string | null;
    updatedAt?: string | null;
};

type WalletSummary = {
    id: string;
    name?: string | null;
    currency: string;
    status: string;
    balance?: string | null;
};

type AppLink = {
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

type AppPayment = {
    id: string;
    reference: string;
    status: string;
    amount?: string | null;
    totalChargedAmount?: string | null;
    currency?: string | null;
    createdAt?: string | null;
};

const ApplicationDetailPage = dc(() => {
    const { t, current } = useLocale();
    const route = useRoute();
    const router = useRouter();
    const canManage = computed(() => hasOneOfAuthorities(["application:manage", "merchant:write"]));
    const canCreateLink = computed(() => hasOneOfAuthorities(["link:write", "links.read"]));

    const app = ref<ApplicationDetail | null>(null);
    const wallet = ref<WalletSummary | null>(null);
    const links = ref<AppLink[]>([]);
    const payments = ref<AppPayment[]>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const tab = ref<Tab>("OVERVIEW");

    const dialogOpen = ref(false);
    const mode = ref<"DESCRIPTIVE" | "SENSITIVE">("DESCRIPTIVE");
    const descriptive = ref({ name: "", businessUseDescription: "", expectedMonthlyVolume: "" });
    const sensitive = ref({ assignedWalletId: "", railWhitelist: "", redirectDomainAllowlist: "", reason: "" });
    const actionLoading = ref(false);
    const formError = ref("");

    const locale = computed<"ar" | "en">(() => (current.value === "ar" ? "ar" : "en"));
    const applicationId = () => String(route.params.id ?? "");

    const load = async () => {
        const id = applicationId();
        if (!id) return;
        loading.value = true;
        error.value = null;
        try {
            const appRes = await api.get(urlsMap.applicationDetail(id));
            const payload = appRes.data?.data ?? appRes.data ?? {};
            const loaded = (payload.application ?? payload) as ApplicationDetail;
            app.value = loaded;

            const [walletRes, linksRes, paymentsRes] = await Promise.allSettled([
                loaded.assignedWalletId ? api.get(urlsMap.walletDetail(loaded.assignedWalletId)) : Promise.resolve(null),
                api.get(urlsMap.linksList, { params: { applicationId: id, pageSize: 50 } }),
                api.get(urlsMap.paymentsList, { params: { applicationId: id, pageSize: 50 } }),
            ]);
            if (walletRes.status === "fulfilled" && walletRes.value) {
                const wp = walletRes.value.data?.data ?? walletRes.value.data ?? {};
                wallet.value = (wp.wallet ?? wp) as WalletSummary;
            } else {
                wallet.value = null;
            }
            if (linksRes.status === "fulfilled") {
                const lp = linksRes.value.data?.data ?? linksRes.value.data ?? {};
                links.value = (lp.links ?? lp.rows ?? lp.items ?? []) as AppLink[];
            } else {
                links.value = [];
            }
            if (paymentsRes.status === "fulfilled") {
                const pp = paymentsRes.value.data?.data ?? paymentsRes.value.data ?? {};
                payments.value = (pp.payments ?? pp.rows ?? pp.items ?? []) as AppPayment[];
            } else {
                payments.value = [];
            }
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            app.value = null;
        } finally {
            loading.value = false;
        }
    };

    void load();
    watch(() => route.params.id, () => void load());

    const currency = computed(() => wallet.value?.currency || app.value?.currency || "LYD");

    const metrics = computed<MetricItem[]>(() => {
        if (!app.value) return [];
        return [
            {
                key: "volume",
                label: t("Expected Monthly Volume"),
                moneyAmount: app.value.expectedMonthlyVolume ?? "0.0000",
                currency: currency.value,
            },
            { key: "links", label: t("Payment Links"), value: String(links.value.length) },
            { key: "payments", label: t("Payments"), value: String(payments.value.length) },
            {
                key: "redirectDomains",
                label: t("Redirect domains"),
                value: String(app.value.redirectDomainAllowlist?.length ?? 0),
            },
        ];
    });

    const tabs = computed(() => [
        { value: "OVERVIEW", label: t("Overview") },
        { value: "LINKS", label: `${t("Payment Links")} (${links.value.length})` },
        { value: "PAYMENTS", label: `${t("Payments")} (${payments.value.length})` },
    ]);

    const openDialog = (nextMode: "DESCRIPTIVE" | "SENSITIVE") => {
        if (!app.value) return;
        mode.value = nextMode;
        formError.value = "";
        descriptive.value = {
            name: app.value.name ?? "",
            businessUseDescription: app.value.businessUseDescription ?? "",
            expectedMonthlyVolume: app.value.expectedMonthlyVolume ?? "",
        };
        sensitive.value = {
            assignedWalletId: app.value.assignedWalletId ?? "",
            railWhitelist: (app.value.railWhitelist ?? []).join(", "),
            redirectDomainAllowlist: (app.value.redirectDomainAllowlist ?? []).join(", "),
            reason: "",
        };
        dialogOpen.value = true;
    };

    const submit = async () => {
        if (!app.value) return;
        actionLoading.value = true;
        formError.value = "";
        try {
            if (mode.value === "DESCRIPTIVE") {
                const body: Record<string, unknown> = {
                    businessUseDescription: descriptive.value.businessUseDescription.trim(),
                };
                if (descriptive.value.name.trim()) body.name = descriptive.value.name.trim();
                if (descriptive.value.expectedMonthlyVolume.trim()) {
                    body.expectedMonthlyVolume = descriptive.value.expectedMonthlyVolume.trim();
                }
                await api.patch(urlsMap.applicationPatch(app.value.id), body);
            } else {
                const sensitivePayload: Record<string, unknown> = {};
                if (sensitive.value.assignedWalletId.trim()) {
                    sensitivePayload.assignedWalletId = sensitive.value.assignedWalletId.trim();
                }
                const rails = sensitive.value.railWhitelist.split(",").map((s) => s.trim()).filter(Boolean);
                if (rails.length > 0) sensitivePayload.railWhitelist = rails;
                const domains = sensitive.value.redirectDomainAllowlist.split(",").map((s) => s.trim()).filter(Boolean);
                if (domains.length > 0) sensitivePayload.redirectDomainAllowlist = domains;
                const body: Record<string, unknown> = { sensitive: sensitivePayload };
                if (sensitive.value.reason.trim()) body.reason = sensitive.value.reason.trim();
                await api.patch(urlsMap.applicationPatch(app.value.id), body);
            }
            dialogOpen.value = false;
            showSnackBar({ type: "success", message: t("Saved") });
            await load();
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            actionLoading.value = false;
        }
    };

    const linkHeaders = computed<TableHeader<AppLink>[]>(() => [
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

    const paymentHeaders = computed<TableHeader<AppPayment>[]>(() => [
        {
            key: "reference",
            label: "Reference",
            Value: ({ row }) => (
                <PgButton size="small" variant="text" onClick={() => void router.push({ name: "PaymentDetail", params: { id: row.id } })}>
                    <span class="pg-mono" dir="ltr">{row.reference.length > 18 ? `${row.reference.slice(0, 18)}…` : row.reference}</span>
                </PgButton>
            ),
        },
        { key: "status", label: "Status", Value: ({ row }) => <StatusBadge status={row.status} /> },
        {
            key: "amount",
            label: "Amount",
            Value: ({ row }) => <MoneyDisplay amount={row.amount ?? row.totalChargedAmount} currency={row.currency || currency.value} size="sm" />,
        },
        { key: "createdAt", label: "Created At", value: (row) => formatTimestamp(row.createdAt, locale.value) },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }) => (
                <PgButton size="small" variant="tonal" onClick={() => void router.push({ name: "PaymentDetail", params: { id: row.id } })}>
                    {t("Open")}
                </PgButton>
            ),
        },
    ]);

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={app.value?.name ?? t("Application")}
                    subtitle={app.value?.id ?? applicationId()}
                    badge="LIVE"
                    badgeTone="info"
                    breadcrumbs={[
                        { label: t("Applications"), to: "/portal/applications" },
                        { label: app.value?.name ?? applicationId() },
                    ]}
                >
                    <div class="d-flex flex-wrap ga-2">
                        <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={() => void load()}>
                            {t("Refresh")}
                        </PgButton>
                        {canManage.value && app.value ? (
                            <>
                                <PgButton variant="tonal" prependIcon="mdi-pencil-outline" onClick={() => openDialog("DESCRIPTIVE")}>
                                    {t("Edit")}
                                </PgButton>
                                <PgButton variant="tonal" prependIcon="mdi-file-edit-outline" onClick={() => openDialog("SENSITIVE")}>
                                    {t("Propose")}
                                </PgButton>
                            </>
                        ) : null}
                        {canCreateLink.value && app.value ? (
                            <PgButton
                                color="primary"
                                prependIcon="mdi-link-plus"
                                onClick={() =>
                                    void router.push({
                                        name: "Links",
                                        query: { create: "1", applicationId: app.value!.id },
                                    })
                                }
                            >
                                {t("Create payment link")}
                            </PgButton>
                        ) : null}
                        {app.value ? (
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-content-copy"
                                onClick={() => {
                                    copyToClipboard(app.value!.id);
                                    showSnackBar({ type: "success", message: t("Copied") });
                                }}
                            >
                                {t("Copy application ID")}
                            </PgButton>
                        ) : null}
                    </div>
                </PageHeader>

                {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}

                <StateView loading={loading.value} minHeight="220px">
                    {app.value ? (
                        <PgStack gap="md">
                            {app.value.pendingChange ? (
                                <PgAlert tone="warning">
                                    {t("This application has a pending sensitive change awaiting review.")}
                                    {app.value.pendingApprovalReason ? ` (${app.value.pendingApprovalReason})` : ""}
                                </PgAlert>
                            ) : null}

                            <PgMetricStrip items={metrics.value} />

                            <SegmentedTabs
                                modelValue={tab.value}
                                tabs={tabs.value}
                                onUpdate:modelValue={(value: string) => (tab.value = value as Tab)}
                            />

                            {tab.value === "OVERVIEW" ? (
                                <SurfaceCard title={t("Application details")}>
                                    <DescriptionList
                                        columns={2}
                                        items={[
                                            { label: t("Application ID"), value: <MonoRef value={app.value.id} /> },
                                            {
                                                label: t("Status"),
                                                value: <StatusBadge status={app.value.status} toneOverride={app.value.status === "ACTIVE" ? "success" : "warning"} />,
                                            },
                                            {
                                                label: t("Wallet"),
                                                value: app.value.assignedWalletId ? (
                                                    <PgButton
                                                        size="small"
                                                        variant="text"
                                                        onClick={() => void router.push({ name: "WalletDetail", params: { id: app.value!.assignedWalletId } })}
                                                    >
                                                        {wallet.value
                                                            ? `${wallet.value.name || wallet.value.id.slice(0, 8)} (${wallet.value.currency})`
                                                            : `${app.value.assignedWalletId.slice(0, 8)}…`}
                                                    </PgButton>
                                                ) : "—",
                                            },
                                            {
                                                label: t("Settlement wallet status"),
                                                value: wallet.value ? <StatusBadge status={wallet.value.status} /> : "—",
                                            },
                                            {
                                                label: t("Expected Monthly Volume"),
                                                value: <MoneyDisplay amount={app.value.expectedMonthlyVolume} currency={currency.value} size="sm" />,
                                            },
                                            {
                                                label: t("Rail Whitelist"),
                                                value: app.value.railWhitelist?.length ? app.value.railWhitelist.join(", ") : t("All"),
                                            },
                                            {
                                                label: t("Redirect Domain Allowlist"),
                                                value: app.value.redirectDomainAllowlist?.length ? app.value.redirectDomainAllowlist.join(", ") : "—",
                                            },
                                            {
                                                label: t("Pending"),
                                                value: app.value.pendingChange ? (
                                                    <StatusBadge status="PENDING" label={t("Pending")} />
                                                ) : (
                                                    <StatusBadge status="APPROVED" label={t("Approved")} />
                                                ),
                                            },
                                            { label: t("Reason"), value: app.value.pendingApprovalReason || "—" },
                                            { label: t("Created At"), value: formatTimestamp(app.value.createdAt, locale.value) },
                                            { label: t("Updated At"), value: formatTimestamp(app.value.updatedAt, locale.value) },
                                        ]}
                                    />
                                    {app.value.businessUseDescription ? (
                                        <p class="text-body-2 text-medium-emphasis mt-3">{app.value.businessUseDescription}</p>
                                    ) : null}
                                </SurfaceCard>
                            ) : null}

                            {tab.value === "LINKS" ? (
                                links.value.length === 0 ? (
                                    <EmptyState title={t("No payment links for this application")} />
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

                            {tab.value === "PAYMENTS" ? (
                                payments.value.length === 0 ? (
                                    <EmptyState title={t("No payments for this application")} />
                                ) : (
                                    <DataTable
                                        title={t("Payments")}
                                        data={payments.value}
                                        headers={paymentHeaders.value}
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

            <FormModal
                modelValue={dialogOpen.value}
                onUpdate:modelValue={(v: any) => (dialogOpen.value = v)}
                title={app.value?.name ?? t("Application")}
                size="md"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={mode.value === "DESCRIPTIVE" ? t("Save Changes") : t("Propose")}
                onSubmit={() => void submit()}
            >
                {mode.value === "DESCRIPTIVE" ? (
                    <SectionFields title={t("Profile")}>
                        <FormField label={t("Application Name")} required>
                            <PgTextField
                                modelValue={descriptive.value.name}
                                onUpdate:modelValue={(v: string) => (descriptive.value.name = v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Sales Channel Description")}>
                            <PgTextarea
                                modelValue={descriptive.value.businessUseDescription}
                                onUpdate:modelValue={(v: string) => (descriptive.value.businessUseDescription = v)}
                                rows={3}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Expected Monthly Volume")}>
                            <PgTextField
                                modelValue={descriptive.value.expectedMonthlyVolume}
                                onUpdate:modelValue={(v: string) => (descriptive.value.expectedMonthlyVolume = v)}
                                hideDetails
                            />
                        </FormField>
                    </SectionFields>
                ) : (
                    <SectionFields title={t("Details")}>
                        <FormField label={t("Assigned Wallet ID")} hint={t("Wallet that receives settlements for this application.")}>
                            <PgTextField
                                modelValue={sensitive.value.assignedWalletId}
                                onUpdate:modelValue={(v: string) => (sensitive.value.assignedWalletId = v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Rail Whitelist")} hint={t("Comma separated, empty means all rails.")}>
                            <PgTextField
                                modelValue={sensitive.value.railWhitelist}
                                onUpdate:modelValue={(v: string) => (sensitive.value.railWhitelist = v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Redirect Domain Allowlist")} hint={t("Comma separated domains.")}>
                            <PgTextField
                                modelValue={sensitive.value.redirectDomainAllowlist}
                                onUpdate:modelValue={(v: string) => (sensitive.value.redirectDomainAllowlist = v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Reason")}>
                            <PgTextarea
                                modelValue={sensitive.value.reason}
                                onUpdate:modelValue={(v: string) => (sensitive.value.reason = v)}
                                rows={2}
                                hideDetails
                            />
                        </FormField>
                    </SectionFields>
                )}
            </FormModal>
        </ScreenContainer>
    );
});

export default ApplicationDetailPage;
