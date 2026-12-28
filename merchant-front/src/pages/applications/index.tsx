import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    FormField,
    FormModal,
    MoneyDisplay,
    PageHeader,
    PgAutocomplete,
    PgButton,
    PgPage as ScreenContainer,
    PgStack,
    PgTextField,
    PgTextarea,
    SectionFields,
    StatusBadge,
    TableRowActions,
    type TableHeader,
} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";

type Application = {
    id: string;
    name: string;
    businessUseDescription: string;
    expectedMonthlyVolume: string;
    currency: string;
    assignedWalletId: string;
    railWhitelist: string[] | null;
    redirectDomainAllowlist: string[];
    status: string;
    pendingChange: boolean;
    pendingApprovalId: string | null;
    pendingApprovalReason: string | null;
    createdAt: string;
};

const ApplicationsPage = dc(() => {
    const { t } = useLocale();
    const router = useRouter();
    const canManage = computed(() => hasOneOfAuthorities(["application:manage", "merchant:write"]));
    const canCreateLink = computed(() => hasOneOfAuthorities(["link:write", "links.read"]));
    const refreshKey = ref(0);

    const dialogOpen = ref(false);
    const selected = ref<Application | null>(null);
    const mode = ref<"CREATE" | "DESCRIPTIVE" | "SENSITIVE">("DESCRIPTIVE");
    const descriptive = ref({ name: "", businessUseDescription: "", expectedMonthlyVolume: "" });
    const sensitive = ref({ assignedWalletId: "", railWhitelist: "", redirectDomainAllowlist: "", reason: "" });
    const walletOptions = ref<{ title: string; value: string }[]>([]);
    const walletOptionsError = ref("");
    const actionLoading = ref(false);
    const formError = ref("");

    const loadWallets = async () => {
        walletOptionsError.value = "";
        try {
            const response = await api.get(urlsMap.options("wallets"), { params: { limit: 100 } });
            const payload = response.data?.data ?? response.data ?? {};
            walletOptions.value = (payload.items ?? []).map((item: { title: string; value: string }) => ({
                title: item.title,
                value: item.value,
            }));
        } catch (e) {
            const message = extractApiErrorMessage(e);
            walletOptions.value = [];
            walletOptionsError.value = message;
            formError.value = message;
        }
    };

    const openCreate = () => {
        selected.value = null;
        mode.value = "CREATE";
        formError.value = "";
        descriptive.value = { name: "", businessUseDescription: "", expectedMonthlyVolume: "" };
        sensitive.value = { assignedWalletId: "", railWhitelist: "", redirectDomainAllowlist: "", reason: "" };
        void loadWallets();
        dialogOpen.value = true;
    };

    const openDialog = (row: Application, nextMode: "DESCRIPTIVE" | "SENSITIVE") => {
        selected.value = row;
        mode.value = nextMode;
        formError.value = "";
        descriptive.value = {
            name: row.name ?? "",
            businessUseDescription: row.businessUseDescription ?? "",
            expectedMonthlyVolume: row.expectedMonthlyVolume ?? "",
        };
        sensitive.value = {
            assignedWalletId: row.assignedWalletId ?? "",
            railWhitelist: (row.railWhitelist ?? []).join(", "),
            redirectDomainAllowlist: (row.redirectDomainAllowlist ?? []).join(", "),
            reason: "",
        };
        dialogOpen.value = true;
    };

    const openDetail = (row: Application) => {
        void router.push({ name: "ApplicationDetail", params: { id: row.id } });
    };

    const submit = async () => {
        actionLoading.value = true;
        formError.value = "";
        try {
            if (mode.value === "CREATE") {
                const name = descriptive.value.name.trim();
                const assignedWalletId = sensitive.value.assignedWalletId.trim();
                if (name.length < 2) {
                    formError.value = t("Enter an application name of at least two characters.");
                    actionLoading.value = false;
                    return;
                }
                if (!assignedWalletId) {
                    formError.value = t("Select a settlement wallet.");
                    actionLoading.value = false;
                    return;
                }
                const payload: Record<string, unknown> = {
                    name,
                    assignedWalletId,
                };
                const desc = descriptive.value.businessUseDescription.trim();
                if (desc) payload.businessUseDescription = desc;
                const vol = descriptive.value.expectedMonthlyVolume.trim();
                if (vol) payload.expectedMonthlyVolume = vol;
                const rails = sensitive.value.railWhitelist.split(",").map((s) => s.trim()).filter(Boolean);
                if (rails.length > 0) payload.railWhitelist = rails;
                const domains = sensitive.value.redirectDomainAllowlist.split(",").map((s) => s.trim()).filter(Boolean);
                if (domains.length > 0) payload.redirectDomainAllowlist = domains;
                await api.post(urlsMap.applicationsList, payload);
                dialogOpen.value = false;
                showSnackBar({ type: "success", message: t("Created") });
                refreshKey.value += 1;
                return;
            }
            if (!selected.value) return;
            if (mode.value === "DESCRIPTIVE") {
                const payload: Record<string, unknown> = {
                    businessUseDescription: descriptive.value.businessUseDescription.trim(),
                };
                const trimmedName = descriptive.value.name.trim();
                if (trimmedName) payload.name = trimmedName;
                const trimmedVolume = descriptive.value.expectedMonthlyVolume.trim();
                if (trimmedVolume) payload.expectedMonthlyVolume = trimmedVolume;
                await api.patch(urlsMap.applicationPatch(selected.value.id), payload);
            } else {
                const sensitivePayload: Record<string, unknown> = {};
                const walletId = sensitive.value.assignedWalletId.trim();
                if (walletId) sensitivePayload.assignedWalletId = walletId;
                const railWhitelist = sensitive.value.railWhitelist.split(",").map((entry) => entry.trim()).filter(Boolean);
                if (railWhitelist.length > 0) sensitivePayload.railWhitelist = railWhitelist;
                const redirectDomainAllowlist = sensitive.value.redirectDomainAllowlist.split(",").map((entry) => entry.trim()).filter(Boolean);
                if (redirectDomainAllowlist.length > 0) sensitivePayload.redirectDomainAllowlist = redirectDomainAllowlist;
                const body: Record<string, unknown> = { sensitive: sensitivePayload };
                const reason = sensitive.value.reason.trim();
                if (reason) body.reason = reason;
                await api.patch(urlsMap.applicationPatch(selected.value.id), body);
            }
            dialogOpen.value = false;
            showSnackBar({ type: "success", message: t("Saved") });
            refreshKey.value += 1;
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            actionLoading.value = false;
        }
    };

    const headers: TableHeader<Application>[] = [
        {
            key: "name",
            label: "Application Name",
            sortKey: "name",
            value: (row) => row.name,
            Value: ({ row }: { row: Application }) => (
                <PgButton size="small" variant="text" onClick={() => openDetail(row)}>
                    {row.name}
                </PgButton>
            ),
        },
        { key: "businessUseDescription", label: "Sales Channel Description", value: (row) => row.businessUseDescription },
        {
            key: "expectedMonthlyVolume",
            label: "Expected Monthly Volume",
            value: (row) => row.expectedMonthlyVolume,
            Value: ({ row }: { row: Application }) => (
                <MoneyDisplay amount={row.expectedMonthlyVolume} currency={row.currency} size="sm" />
            ),
        },
        {
            key: "assignedWalletId",
            label: "Wallet",
            value: (row) => row.assignedWalletId,
            Value: ({ row }: { row: Application }) =>
                row.assignedWalletId ? (
                    <PgButton
                        size="small"
                        variant="text"
                        onClick={() => void router.push({ name: "WalletDetail", params: { id: row.assignedWalletId } })}
                    >
                        <span class="pg-mono" dir="ltr">{`${row.assignedWalletId.slice(0, 8)}…`}</span>
                    </PgButton>
                ) : (
                    <>—</>
                ),
        },
        {
            key: "railWhitelist",
            label: "Rail Whitelist",
            value: (row) => (row.railWhitelist?.length ? row.railWhitelist.join(", ") : t("All")),
        },
        {
            key: "status",
            label: "Status",
            sortKey: "status",
            Value: ({ row }: { row: Application }) => (
                <StatusBadge status={row.status} toneOverride={row.status === "ACTIVE" ? "success" : "warning"} />
            ),
        },
        {
            key: "pendingChange",
            label: "Pending",
            Value: ({ row }: { row: Application }) =>
                row.pendingChange ? (
                    <StatusBadge status="PENDING" label={t("Pending")} />
                ) : (
                    <StatusBadge status="APPROVED" label={t("Approved")} />
                ),
        },
        { key: "pendingApprovalReason", label: "Reason", value: (row) => row.pendingApprovalReason ?? "—" },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }: { row: Application }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Open"),
                        icon: "mdi-text-search",
                        onClick: () => openDetail(row),
                    }}
                    items={[
                        {
                            key: "createLink",
                            label: t("Create payment link"),
                            icon: "mdi-link-plus",
                            hidden: !canCreateLink.value,
                            onClick: () =>
                                void router.push({
                                    name: "Links",
                                    query: { create: "1", applicationId: row.id },
                                }),
                        },
                        {
                            key: "edit",
                            label: t("Edit"),
                            icon: "mdi-pencil-outline",
                            hidden: !canManage.value,
                            onClick: () => openDialog(row, "DESCRIPTIVE"),
                        },
                        {
                            key: "propose",
                            label: t("Propose"),
                            icon: "mdi-file-edit-outline",
                            hidden: !canManage.value,
                            onClick: () => openDialog(row, "SENSITIVE"),
                        },
                        {
                            key: "copy",
                            label: t("Copy application ID"),
                            icon: "mdi-content-copy",
                            onClick: () => {
                                copyToClipboard(row.id);
                                showSnackBar({ type: "success", message: t("Copied") });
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
                    title={t("Applications")}
                    subtitle={t("Payment applications, environments, and configuration.")}
                >
                    {canManage.value ? (
                        <PgButton variant="tonal" onClick={openCreate}>
                            {t("Create")}
                        </PgButton>
                    ) : null}
                </PageHeader>

                {/* Server-driven via tableRegistry.Applications */}
                <DataTable
                    title={t("Applications")}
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
                modelValue={dialogOpen.value}
                onUpdate:modelValue={(v: any) => (dialogOpen.value = v)}
                title={mode.value === "CREATE" ? t("Create Application") : (selected.value?.name ?? t("Application"))}
                size="md"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={mode.value === "CREATE" ? t("Create") : mode.value === "DESCRIPTIVE" ? t("Save Changes") : t("Propose")}
                onSubmit={() => void submit()}
            >
                {mode.value === "CREATE" ? (
                    <>
                        <SectionFields title={t("Profile")}>
                            <FormField label={t("Application Name")} required>
                                <PgTextField
                                    modelValue={descriptive.value.name}
                                    onUpdate:modelValue={(v: string) => (descriptive.value.name = v)}
                                    hideDetails
                                />
                            </FormField>
                            <FormField label={t("Settlement Wallet")} required>
                                <PgAutocomplete
                                    items={walletOptions.value}
                                    itemTitle="title"
                                    itemValue="value"
                                    modelValue={sensitive.value.assignedWalletId}
                                    onUpdate:modelValue={(v: string) => (sensitive.value.assignedWalletId = v ?? "")}
                                    hideDetails
                                />
                            </FormField>
                            {walletOptionsError.value ? (
                                <PgButton size="sm" variant="outlined" onClick={() => void loadWallets()}>
                                    {t("Retry")}
                                </PgButton>
                            ) : null}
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
                        <SectionFields title={t("Settings")}>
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
                        </SectionFields>
                    </>
                ) : mode.value === "DESCRIPTIVE" ? (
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

export default ApplicationsPage;
