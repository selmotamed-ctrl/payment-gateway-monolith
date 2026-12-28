import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgAutocomplete, PgButton, PgSwitch, PgTextField, PgStack, MetaPill} from "@pg/ui";
import { hasOneOfAuthorities } from "@/state/user";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import {TableRowActions} from "@pg/ui";
import type { TableHeader } from "@pg/ui";
import {SectionFields} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";

import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {SurfaceCard} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MonoRef} from "@pg/ui";
type AccessToken = {
    id: string;
    name: string;
    tokenPrefix: string;
    tokenVersion?: number;
    publicId?: string | null;
    scopes: string[];
    ipWhitelistEnabled: boolean;
    ipAllowlist: string[];
    lastUsedAt: string | null;
    expiresAt: string | null;
    revokedAt: string | null;
    createdAt: string;
};

const AVAILABLE_SCOPES = [
    "link:read",
    "link:write",
    "payment:read",
    "payment:write",
    "event:read",
    "webhook:manage",
    "report:read",
];

const DeveloperTokensPage = dc(() => {
    const { t } = useLocale();
    // Every token write route (`POST /tokens`, `PUT /tokens/:id/ips`, `DELETE /tokens/:id`)
    // requires the privileged `token:manage` authority, which the backend grants only to a
    // MERCHANT_ADMIN (the `tokens.create`/`tokens.revoke` UI projection is broader and would let a
    // staff member see actions the API rejects).
    const canManageTokens = computed(() => hasOneOfAuthorities(["token:manage"]));
    const refreshKey = ref(0);
    const applications = ref<Array<{ id: string; name: string }>>([]);

    const createOpen = ref(false);
    const form = ref({
        name: "",
        applicationId: "",
        scopes: ["link:read", "payment:read"] as string[],
        tokenVersion: 2 as 1 | 2,
        ipWhitelistEnabled: false,
        ipAllowlist: "",
    });
    const createdSecret = ref<string | null>(null);
    const actionLoading = ref(false);
    const formError = ref("");

    const ipOpen = ref(false);
    const activeToken = ref<AccessToken | null>(null);
    const ipModalEnabled = ref(false);
    const ipList = ref("");

    const loadApplications = async () => {
        try {
            const appsResponse = await api.get(urlsMap.applicationsList, { params: { pageSize: 200 } });
            const appsPayload = appsResponse?.data?.data ?? appsResponse?.data ?? {};
            const appsList = appsPayload.applications ?? appsPayload.rows ?? appsPayload.items ?? [];
            applications.value = appsList.map((a: any) => ({ id: a.id, name: a.name }));
        } catch {
            applications.value = [];
        }
    };

    void loadApplications();

    const createValidationError = computed(() => {
        const length = Array.from(form.value.name.trim()).length;
        if (length < 2 || length > 120) return t("Enter a token name with 2 to 120 characters.");
        if (!form.value.scopes.length) return t("Select at least one scope.");
        return "";
    });

    const createToken = async () => {
        if (actionLoading.value) return;
        formError.value = "";
        if (!canManageTokens.value) {
            formError.value = t("You do not have permission to manage API tokens.");
            return;
        }
        if (createValidationError.value) {
            formError.value = createValidationError.value;
            return;
        }
        const cidrs = form.value.ipAllowlist
            .split(",")
            .map((entry) => entry.trim())
            .filter((entry) => !!entry);
        if (form.value.ipWhitelistEnabled && cidrs.length === 0) {
            formError.value = t("IP allowlist needs at least one CIDR.");
            return;
        }
        actionLoading.value = true;
        try {
            const response = await api.post(urlsMap.tokensList, {
                name: form.value.name.trim(),
                scopes: form.value.scopes,
                tokenVersion: form.value.tokenVersion,
                ...(form.value.applicationId ? { applicationId: form.value.applicationId } : {}),
                // The allowlist is only sent when the toggle is on; an empty list clears it.
                ...(form.value.ipWhitelistEnabled ? { allowedCidrs: cidrs } : {}),
            });
            const payload = response.data?.data ?? response.data ?? {};
            createdSecret.value = payload.token ?? payload.secret ?? null;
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

    const revoke = async (token: AccessToken) => {
        if (!canManageTokens.value) {
            showSnackBar({
                type: "error",
                message: t("You do not have permission to manage API tokens."),
            });
            return;
        }
        try {
            await api.delete(urlsMap.tokenDetail(token.id));
            showSnackBar({ type: "success", message: t("Revoke") });
            refreshKey.value += 1;
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
    };

    const saveIps = async () => {
        if (!activeToken.value) {
            return;
        }
        formError.value = "";
        if (!canManageTokens.value) {
            formError.value = t("You do not have permission to manage API tokens.");
            return;
        }
        const allowedCidrs = ipModalEnabled.value
            ? ipList.value
                  .split(",")
                  .map((entry) => entry.trim())
                  .filter((entry) => !!entry)
            : [];
        if (ipModalEnabled.value && allowedCidrs.length === 0) {
            formError.value = t("IP allowlist needs at least one CIDR.");
            return;
        }
        actionLoading.value = true;
        try {
            await api.put(urlsMap.tokenIps(activeToken.value.id), {
                allowedCidrs,
            });
            ipOpen.value = false;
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

    const headers: TableHeader<AccessToken>[] = [
        { key: "name", label: "Token Name", sortKey: "name", value: (row) => row.name },
        {
            key: "tokenPrefix",
            label: "Token Prefix",
            value: (row) => row.tokenPrefix || (row as any).lastFour || row.publicId || "—",
            Value: ({ row }: { row: AccessToken }) => (
                <ThemedView style={{ flexDirection: "row", gap: "6px", alignItems: "center" }}>
                    <MonoRef value={row.tokenPrefix || (row as any).lastFour || row.publicId || "—"} truncate={22} />
                    <MetaPill size="x-small" color={(row.tokenVersion ?? 1) === 2 ? "info" : "neutral"}>
                        {`v${row.tokenVersion ?? 1}`}
                    </MetaPill>
                </ThemedView>
            ),
        },
        { key: "scopes", label: "Scopes", value: (row) => (row.scopes ?? []).join(", ") },
        {
            key: "ipWhitelistEnabled",
            label: "IP Whitelist",
            Value: ({ row }: { row: AccessToken }) => {
                const enabled = row.ipWhitelistEnabled ?? (((row as any).allowedCidrs ?? []).length > 0);
                return (
                    <StatusBadge
                        status={enabled ? "ON" : "OFF"}
                        label={enabled ? t("On") : t("Off")}
                        toneOverride={enabled ? "success" : "neutral"}
                    />
                );
            },
        },
        {
            key: "ipAllowlist",
            label: "CIDR",
            value: (row) => (row.ipAllowlist ?? (row as any).allowedCidrs ?? []).join(", ") || "—",
            Value: ({ row }: { row: AccessToken }) => {
                const cidrs: string[] = row.ipAllowlist ?? (row as any).allowedCidrs ?? [];
                return cidrs.length ? (
                    <ThemedView style={{ flexDirection: "row", gap: "4px", flexWrap: "wrap" }}>
                        {cidrs.map((cidr) => (
                            <MonoRef key={cidr} value={cidr} />
                        ))}
                    </ThemedView>
                ) : (
                    <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                );
            },
        },
        { key: "lastUsedAt", label: "Last Used", sortKey: "lastUsedAt", value: (row) => row.lastUsedAt ?? t("Never") },
        { key: "expiresAt", label: "Expires", value: (row) => row.expiresAt ?? t("Never") },
        {
            key: "revokedAt",
            label: "Status",
            Value: ({ row }: { row: AccessToken }) => (
                <StatusBadge
                    status={row.revokedAt ? "INACTIVE" : "ACTIVE"}
                    label={row.revokedAt ? t("Inactive") : t("Active")}
                    toneOverride={row.revokedAt ? "neutral" : "success"}
                />
            ),
        },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }: { row: AccessToken }) => {
                const cidrs: string[] = row.ipAllowlist ?? (row as any).allowedCidrs ?? [];
                const enabled = row.ipWhitelistEnabled ?? cidrs.length > 0;
                return (
                    <TableRowActions
                        primaryAction={{
                            label: t("IP Whitelist"),
                            icon: "mdi-shield-edit-outline",
                            disabled: !canManageTokens.value,
                            onClick: () => {
                                activeToken.value = row;
                                ipModalEnabled.value = Boolean(enabled);
                                ipList.value = cidrs.join(", ");
                                formError.value = "";
                                ipOpen.value = true;
                            },
                        }}
                        items={[
                            {
                                key: "copy",
                                label: t("Copy token ID"),
                                icon: "mdi-content-copy",
                                onClick: () => {
                                    copyToClipboard(row.id);
                                    showSnackBar({ type: "success", message: t("Copied") });
                                },
                            },
                            {
                                key: "revoke",
                                label: t("Revoke"),
                                icon: "mdi-key-remove",
                                danger: true,
                                disabled: !canManageTokens.value || !!row.revokedAt,
                                dividerBefore: true,
                                onClick: () => void revoke(row),
                            },
                        ]}
                    />
                );
            },
        },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Developer Tokens")} subtitle={t("API credentials and IP allow-lists for integrations.")}>
                        {canManageTokens.value ? (
                            <PgButton
                                variant="tonal"
                                onClick={() => {
                                    form.value = { name: "", applicationId: "", scopes: ["link:read", "payment:read"], tokenVersion: 2, ipWhitelistEnabled: false, ipAllowlist: "" };
                                    formError.value = "";
                                    createOpen.value = true;
                                }}
                            >
                                {t("Create Token")}
                            </PgButton>
                        ) : (
                            <></>
                        )}
                </PageHeader>

                {!canManageTokens.value && (
                    <PgAlert tone="info" density="compact">
                        {t("You do not have permission to manage API tokens.")}
                    </PgAlert>
                )}

                {createdSecret.value && (
                    <SurfaceCard title={t("Secret")}>
                        <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                            <MonoRef
                                value={createdSecret.value}
                                onCopied={() => showSnackBar({ type: "success", message: t("Copied") })}
                            />
                            <p style={{ fontSize: "12px", color: "var(--pg-ink-muted)", margin: 0 }}>
                                {t("This secret is shown once. Store it securely.")}
                            </p>
                        </div>
                    </SurfaceCard>
                )}

                {/* Server-driven via tableRegistry.DeveloperTokens */}
                <DataTable
                    title={t("Developer Tokens")}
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
                title={t("Create Token")}
                size="md"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={t("Create Token")}
                onInvalid={() => { formError.value = createValidationError.value; }}
                onSubmit={() => void createToken()}
            >
                <SectionFields title={t("Details")}>
                    <FormField label={t("Token Name")} required>
                        <PgTextField
                            modelValue={form.value.name}
                            onUpdate:modelValue={(v: string) => { form.value.name = v; formError.value = ""; }}
                            hideDetails
                        />
                    </FormField>
                    <FormField
                        label={t("Application (optional)")}
                        hint={t("Each token works with one application. Leave this blank to use the oldest application you can access. If a request requires an application ID, use that application’s ID.")}
                    >
                        <PgAutocomplete
                            items={applications.value.map((app) => ({ title: app.name, value: app.id }))}
                            modelValue={form.value.applicationId || null}
                            onUpdate:modelValue={(v: string | null) => (form.value.applicationId = v ?? "")}
                            clearable
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Token Format")} required>
                        <PgAutocomplete
                            modelValue={String(form.value.tokenVersion)}
                            onUpdate:modelValue={(v: string) => (form.value.tokenVersion = v === "1" ? 1 : 2)}
                            items={[
                                { title: t("v2 — Scoped Public ID + HMAC (Recommended)"), value: "2" },
                                { title: t("v1 — Legacy SHA-256"), value: "1" },
                            ]}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Scopes")} required>
                        <PgAutocomplete
                            modelValue={form.value.scopes}
                            onUpdate:modelValue={(v: string[]) => { form.value.scopes = v ?? []; formError.value = ""; }}
                            items={AVAILABLE_SCOPES}
                            multiple
                            chips
                            hideDetails
                        />
                    </FormField>
                    <PgSwitch
                        modelValue={form.value.ipWhitelistEnabled}
                        onUpdate:modelValue={(v: boolean) => (form.value.ipWhitelistEnabled = v)}
                        label={t("Enable IP allowlist")}
                        hideDetails
                    />
                    {form.value.ipWhitelistEnabled && (
                        <FormField label={t("IP Whitelist")} hint={t("Comma separated CIDR ranges.")}>
                            <PgTextField
                                modelValue={form.value.ipAllowlist}
                                onUpdate:modelValue={(v: string) => (form.value.ipAllowlist = v)}
                                hideDetails
                            />
                        </FormField>
                    )}
                </SectionFields>
            </FormModal>

            <FormModal
                modelValue={ipOpen.value}
                onUpdate:modelValue={(v: any) => (ipOpen.value = v)}
                title={activeToken.value?.name ?? t("API token")}
                size="sm"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={t("Save")}
                onSubmit={() => void saveIps()}
            >
                <SectionFields title={t("IP Whitelist")}>
                    <PgSwitch
                        modelValue={ipModalEnabled.value}
                        onUpdate:modelValue={(v: boolean) => (ipModalEnabled.value = v)}
                        label={t("Enable IP allowlist")}
                        hideDetails
                    />
                    {ipModalEnabled.value && (
                        <FormField label={t("CIDR")} hint={t("Comma separated CIDR ranges.")}>
                            <PgTextField
                                modelValue={ipList.value}
                                onUpdate:modelValue={(v: string) => (ipList.value = v)}
                                hideDetails
                            />
                        </FormField>
                    )}
                </SectionFields>
            </FormModal>
        </ScreenContainer>
    );
});

export default DeveloperTokensPage;
