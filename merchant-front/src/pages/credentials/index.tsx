import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    FormField,
    FormModal,
    MonoRef,
    PageHeader,
    PgAutocomplete,
    PgButton,
    PgDialog,
    PgPage as ScreenContainer,
    PgStack,
    PgTextField,
    SectionFields,
    StateView,
    StatusBadge,
    TableRowActions,
    type TableHeader,
} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
/**
 * The merchant credential-set DTO. `label` is the display name (the create API
 * still calls it `name`); the secret is write-only and is never returned, only
 * `hasSecret` and the last connectivity check are readable.
 */
type CredentialSet = {
    id: string;
    label?: string | null;
    name?: string | null;
    gatewayCode?: string | null;
    env?: "SANDBOX" | "LIVE" | null;
    ownerType?: "PLATFORM" | "MERCHANT" | null;
    settlementTarget?: "PLATFORM_CLEARING" | "MERCHANT_DIRECT" | "PROVIDER_HELD" | null;
    status?: string | null;
    lastCheckedAt?: string | null;
    checkResult?: string | null;
    hasSecret?: boolean | null;
};

const textOrDash = (value: unknown): string =>
    typeof value === "string" && value.trim().length > 0 ? value : "—";

const credentialLabel = (row: CredentialSet): string => textOrDash(row.label ?? row.name);

const CredentialsPage = dc(() => {
    const { t } = useLocale();
    const refreshKey = ref(0);
    const detailOpen = ref(false);
    const detailLoading = ref(false);
    const detailData = ref<{
        id: string;
        gatewayCode: string;
        env: string;
        status: string;
        settlementTarget: string;
        lastVerifiedAt: string | null;
        entries: Array<{ key: string | null; type: string | null; isSecret: boolean; value: string }>;
    } | null>(null);

    const dialogOpen = ref(false);
    const editing = ref<CredentialSet | null>(null);
    const form = ref({
        label: "",
        gatewayCode: "",
        externalMerchantId: "",
        env: "SANDBOX" as "SANDBOX" | "LIVE",
        settlementTarget: "MERCHANT_DIRECT" as "PLATFORM_CLEARING" | "MERCHANT_DIRECT" | "PROVIDER_HELD",
        username: "",
        secret: "",
        secretRef: "",
    });
    const actionLoading = ref(false);
    const formError = ref("");

    const openDetail = async (row: CredentialSet) => {
        detailOpen.value = true;
        detailLoading.value = true;
        detailData.value = null;
        try {
            const response = await api.get(urlsMap.credentialSetDetail(row.id));
            detailData.value = (response.data?.data ?? response.data ?? null) as typeof detailData.value;
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            detailOpen.value = false;
        } finally {
            detailLoading.value = false;
        }
    };

    const openDialog = (row: CredentialSet | null) => {
        editing.value = row;
        formError.value = "";
        form.value = {
            label: row?.label ?? row?.name ?? "",
            gatewayCode: row?.gatewayCode ?? "",
            externalMerchantId: "",
            env: row?.env ?? "SANDBOX",
            settlementTarget: row?.settlementTarget ?? "MERCHANT_DIRECT",
            username: "",
            secret: "",
            secretRef: "",
        };
        dialogOpen.value = true;
    };

    const save = async () => {
        actionLoading.value = true;
        formError.value = "";
        try {
            const entries = [
                ...(form.value.username
                    ? [{ key: "username", type: "BODY", value: form.value.username, isSecret: false }]
                    : []),
                ...(form.value.secret
                    ? [{ key: "secret", type: "BODY", value: form.value.secret, isSecret: true }]
                    : []),
                ...(form.value.secretRef
                    ? [{ key: "secretRef", type: "BODY", value: form.value.secretRef, isSecret: true }]
                    : []),
            ];
            if (entries.length === 0) {
                // `entries` is required by the core create/update schema; sending
                // none would either fail validation or silently clear the secret.
                formError.value = t("Enter at least one credential value to save");
                actionLoading.value = false;
                return;
            }
            if (!editing.value && !form.value.label.trim()) {
                formError.value = t("Credential name is required");
                actionLoading.value = false;
                return;
            }
            if (!editing.value && !form.value.gatewayCode.trim()) {
                formError.value = t("Gateway code is required");
                actionLoading.value = false;
                return;
            }
            const entryFields = { entries };
            if (editing.value) {
                await api.put(urlsMap.credentialSetDetail(editing.value.id), entryFields);
            } else {
                await api.post(urlsMap.credentialSetsList, {
                    name: form.value.label,
                    gatewayCode: form.value.gatewayCode,
                    externalMerchantId: form.value.externalMerchantId.trim(),
                    env: form.value.env,
                    settlementTarget: form.value.settlementTarget,
                    ...entryFields,
                });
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

    const checkResultLabel = (row: CredentialSet): string => {
        if (row.checkResult === "true" || row.checkResult === "OK") return t("Passed");
        if (row.checkResult === "false" || row.checkResult === "ERROR") return t("Failed");
        return textOrDash(row.checkResult);
    };

    const headers: TableHeader<CredentialSet>[] = [
        { key: "label", label: "Credential Name", value: (row) => credentialLabel(row) },
        { key: "gatewayCode", label: "Gateway Code", sortKey: "gatewayCode", value: (row) => textOrDash(row.gatewayCode) },
        { key: "env", label: "Environment", sortKey: "env", value: (row) => textOrDash(row.env) },
        { key: "settlementTarget", label: "Settlement Target", value: (row) => textOrDash(row.settlementTarget) },
        {
            key: "status",
            label: "Status",
            sortKey: "status",
            Value: ({ row }: { row: CredentialSet }) => (
                <StatusBadge status={textOrDash(row.status)} toneOverride={row.status === "ACTIVE" ? "success" : "warning"} />
            ),
        },
        {
            key: "hasSecret",
            label: "Secret",
            Value: ({ row }: { row: CredentialSet }) => (
                <StatusBadge
                    status={row.hasSecret ? "WRITE_ONLY" : "NOT_SET"}
                    label={row.hasSecret ? t("Write Only") : t("Not set")}
                    toneOverride={row.hasSecret ? "warning" : "neutral"}
                />
            ),
        },
        { key: "lastCheckedAt", label: "Last Checked", value: (row) => textOrDash(row.lastCheckedAt) },
        { key: "checkResult", label: "Credential Check", value: (row) => checkResultLabel(row) },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }: { row: CredentialSet }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Details"),
                        icon: "mdi-text-search",
                        onClick: () => void openDetail(row),
                    }}
                    items={[
                        {
                            key: "edit",
                            label: t("Edit"),
                            icon: "mdi-pencil-outline",
                            onClick: () => openDialog(row),
                        },
                        {
                            key: "copy",
                            label: t("Copy credential ID"),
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
                <PageHeader title={t("Merchant Credentials")} subtitle={t("Gateway credential sets and rotation posture.")}>
                        <PgButton variant="tonal" onClick={() => openDialog(null)}>
                            {t("Create")}
                        </PgButton>
                </PageHeader>

                {/* Server-driven via tableRegistry.Credentials */}
                <DataTable
                    title={t("Merchant Credentials")}
                    data={[]}
                    headers={headers}
                    loading={false}
                    showNumber={true}
                    xlsx={true}
                    noElevation={true}
                    refreshKey={refreshKey.value}
                />
            </PgStack>

            <PgDialog
                modelValue={detailOpen.value}
                onUpdate:modelValue={(v: boolean) => {
                    detailOpen.value = v;
                }}
                title={t("Credential Details")}
                subtitle={detailData.value?.gatewayCode ?? ""}
                size="md"
                v-slots={{
                    footer: () => (
                        <PgButton variant="text" onClick={() => (detailOpen.value = false)}>
                            {t("Close")}
                        </PgButton>
                    ),
                }}
            >
                <StateView loading={detailLoading.value} minHeight="120px">
                    {detailData.value ? (
                        <PgStack gap="md">
                            <DescriptionList
                                columns={2}
                                items={[
                                    { label: t("Credential ID"), value: <MonoRef value={detailData.value.id} /> },
                                    { label: t("Gateway Code"), value: detailData.value.gatewayCode },
                                    { label: t("Environment"), value: detailData.value.env },
                                    { label: t("Settlement Target"), value: detailData.value.settlementTarget },
                                    { label: t("Status"), value: <StatusBadge status={detailData.value.status} /> },
                                    { label: t("Last Checked"), value: detailData.value.lastVerifiedAt ?? "—" },
                                ]}
                            />
                            <SectionFields title={t("Configured fields")}>
                                <DescriptionList
                                    columns={2}
                                    items={(detailData.value.entries ?? []).map((entry) => ({
                                        label: `${entry.key ?? "—"} (${entry.type ?? "—"})`,
                                        value: entry.value,
                                    }))}
                                />
                            </SectionFields>
                        </PgStack>
                    ) : null}
                </StateView>
            </PgDialog>

            <FormModal
                modelValue={dialogOpen.value}
                onUpdate:modelValue={(v: any) => (dialogOpen.value = v)}
                title={editing.value ? t("Edit Credential") : t("Create Credential")}
                size="md"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={t("Save")}
                onSubmit={() => void save()}
            >
                <SectionFields title={t("Details")}>
                    <FormField label={t("Credential Name")} required>
                        <PgTextField
                            modelValue={form.value.label}
                            onUpdate:modelValue={(v: string) => (form.value.label = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Gateway Code")} required>
                        <PgTextField
                            modelValue={form.value.gatewayCode}
                            onUpdate:modelValue={(v: string) => (form.value.gatewayCode = v)}
                            disabled={!!editing.value}
                            hideDetails
                        />
                    </FormField>
                    {!editing.value && (
                        <FormField label={t("External Merchant ID")} required>
                            <PgTextField
                                modelValue={form.value.externalMerchantId}
                                onUpdate:modelValue={(v: string) => (form.value.externalMerchantId = v)}
                                hideDetails
                            />
                        </FormField>
                    )}
                    <FormField label={t("Environment")} required>
                        <PgAutocomplete
                            items={["SANDBOX", "LIVE"]}
                            modelValue={form.value.env}
                            onUpdate:modelValue={(v: any) => (form.value.env = v)}
                            disabled={!!editing.value}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Settlement Target")} required>
                        <PgAutocomplete
                            items={["PLATFORM_CLEARING", "MERCHANT_DIRECT", "PROVIDER_HELD"]}
                            modelValue={form.value.settlementTarget}
                            onUpdate:modelValue={(v: any) => (form.value.settlementTarget = v)}
                            disabled={!!editing.value}
                            hideDetails
                        />
                    </FormField>
                </SectionFields>
                <SectionFields title={t("Secret")}>
                    <FormField label={t("Username")}>
                        <PgTextField
                            modelValue={form.value.username}
                            onUpdate:modelValue={(v: string) => (form.value.username = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Secret")} hint={t("Write Only")}>
                        <PgTextField
                            type="password"
                            modelValue={form.value.secret}
                            onUpdate:modelValue={(v: string) => (form.value.secret = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Secret Reference")}>
                        <PgTextField
                            modelValue={form.value.secretRef}
                            onUpdate:modelValue={(v: string) => (form.value.secretRef = v)}
                            hideDetails
                        />
                    </FormField>
                </SectionFields>
            </FormModal>
        </ScreenContainer>
    );
});

export default CredentialsPage;
