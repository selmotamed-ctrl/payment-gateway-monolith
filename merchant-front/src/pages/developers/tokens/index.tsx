import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAutocomplete, PgButton, PgTextField, PgStack, MetaPill} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {StateView} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import {TableRowActions} from "@pg/ui";
import type { TableHeader } from "@pg/ui";
import {SectionFields} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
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
    const rows = ref<AccessToken[]>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const search = ref<string | null>(null);

    const createOpen = ref(false);
    const form = ref({
        name: "",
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
    const ipList = ref("");

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            const response = await api.get(urlsMap.tokensList, {
                params: { search: search.value || undefined },
            });
            const payload = response.data?.data ?? response.data ?? {};
            const tokens = payload.tokens ?? payload.rows ?? payload.items ?? [];
            rows.value = tokens.map((token: any) => ({
                ...token,
                tokenPrefix: token.tokenPrefix ?? token.lastFour ?? "",
                ipAllowlist: token.ipAllowlist ?? token.allowedCidrs ?? [],
                ipWhitelistEnabled: token.ipWhitelistEnabled ?? (token.allowedCidrs ?? []).length > 0,
            }));
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            rows.value = [];
        } finally {
            loading.value = false;
        }
    };

    void load();

    const createToken = async () => {
        actionLoading.value = true;
        formError.value = "";
        try {
            const cidrs = form.value.ipAllowlist
                .split(",")
                .map((entry) => entry.trim())
                .filter((entry) => !!entry);
            const response = await api.post(urlsMap.tokensList, {
                name: form.value.name,
                scopes: form.value.scopes,
                tokenVersion: form.value.tokenVersion,
                ...(form.value.ipWhitelistEnabled && cidrs.length ? { allowedCidrs: cidrs } : {}),
            });
            const payload = response.data?.data ?? response.data ?? {};
            createdSecret.value = payload.token ?? payload.secret ?? null;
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

    const revoke = async (token: AccessToken) => {
        try {
            await api.delete(urlsMap.tokenDetail(token.id));
            showSnackBar({ type: "success", message: t("Revoke") });
            await load();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
    };

    const saveIps = async () => {
        if (!activeToken.value) {
            return;
        }
        actionLoading.value = true;
        formError.value = "";
        try {
            await api.put(urlsMap.tokenIps(activeToken.value.id), {
                allowedCidrs: ipList.value
                    .split(",")
                    .map((entry) => entry.trim())
                    .filter((entry) => !!entry),
            });
            ipOpen.value = false;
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

    const headers: TableHeader<AccessToken>[] = [
        { key: "name", label: "Token Name", value: (row) => row.name },
        {
            key: "tokenPrefix",
            label: "Token Prefix",
            Value: ({ row }: { row: AccessToken }) => (
                <ThemedView style={{ flexDirection: "row", gap: "6px", alignItems: "center" }}>
                    <MonoRef value={row.publicId ?? row.tokenPrefix} truncate={16} />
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
            Value: ({ row }: { row: AccessToken }) => (
                <StatusBadge
                    status={row.ipWhitelistEnabled ? "ON" : "OFF"}
                    label={row.ipWhitelistEnabled ? t("On") : t("Off")}
                    toneOverride={row.ipWhitelistEnabled ? "success" : "neutral"}
                />
            ),
        },
        {
            key: "ipAllowlist",
            label: "CIDR",
            Value: ({ row }: { row: AccessToken }) =>
                (row.ipAllowlist ?? []).length ? (
                    <ThemedView style={{ flexDirection: "row", gap: "4px", flexWrap: "wrap" }}>
                        {(row.ipAllowlist ?? []).map((cidr) => (
                            <MonoRef key={cidr} value={cidr} />
                        ))}
                    </ThemedView>
                ) : (
                    <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                ),
        },
        { key: "lastUsedAt", label: "Last Used", value: (row) => row.lastUsedAt ?? t("Never") },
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
            Value: ({ row }: { row: AccessToken }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("IP Whitelist"),
                        icon: "mdi-shield-edit-outline",
                        onClick: () => {
                            activeToken.value = row;
                            ipList.value = (row.ipAllowlist ?? []).join(", ");
                            formError.value = "";
                            ipOpen.value = true;
                        },
                    }}
                    items={[
                        {
                            key: "revoke",
                            label: t("Revoke"),
                            icon: "mdi-key-remove",
                            danger: true,
                            disabled: !!row.revokedAt,
                            dividerBefore: true,
                            onClick: () => void revoke(row),
                        },
                    ]}
                />
            ),
        },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Developer Tokens")} subtitle={t("API credentials and IP allow-lists for integrations.")}>
                        <PgButton
                            variant="tonal"
                            onClick={() => {
                                form.value = { name: "", scopes: ["link:read", "payment:read"], tokenVersion: 2, ipWhitelistEnabled: false, ipAllowlist: "" };
                                formError.value = "";
                                createOpen.value = true;
                            }}
                        >
                            {t("Create Token")}
                        </PgButton>
                </PageHeader>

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

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <DataTable
                        title={t("Developer Tokens")}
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
                title={t("Create Token")}
                size="md"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={t("Create Token")}
                onSubmit={() => void createToken()}
            >
                <SectionFields title={t("Details")}>
                    <FormField label={t("Token Name")} required>
                        <PgTextField
                            modelValue={form.value.name}
                            onUpdate:modelValue={(v: string) => (form.value.name = v)}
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
                            onUpdate:modelValue={(v: string[]) => (form.value.scopes = v)}
                            items={AVAILABLE_SCOPES}
                            multiple
                            chips
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("IP Whitelist")} hint={t("Comma separated CIDR ranges.")}>
                        <PgTextField
                            modelValue={form.value.ipAllowlist}
                            onUpdate:modelValue={(v: string) => (form.value.ipAllowlist = v)}
                            hideDetails
                        />
                    </FormField>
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
                <FormField label={t("CIDR")} hint={t("Comma separated CIDR ranges.")}>
                    <PgTextField
                        modelValue={ipList.value}
                        onUpdate:modelValue={(v: string) => (ipList.value = v)}
                        hideDetails
                    />
                </FormField>
            </FormModal>
        </ScreenContainer>
    );
});

export default DeveloperTokensPage;
