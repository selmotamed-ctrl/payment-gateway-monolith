import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgButton, PgAutocomplete, PgTextField, PgStack} from "@pg/ui";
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

import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
type TeamMember = {
    id: string;
    name?: string | null;
    fullName?: string | null;
    username?: string | null;
    email?: string | null;
    phone?: string | null;
    role?: string | null;
    appScopeIds?: string[] | null;
    app_scope_ids?: string[] | null;
    authoritiesMap?: Record<string, boolean> | string[] | null;
    status?: string | null;
    createdAt?: string | null;
};

const memberName = (member: TeamMember | null): string =>
    member?.name?.trim() || member?.fullName?.trim() || member?.email?.trim() || "—";

const memberScopeIds = (member: TeamMember | null): string[] => {
    const raw = member?.appScopeIds ?? member?.app_scope_ids;
    return Array.isArray(raw) ? raw.filter((value): value is string => typeof value === "string") : [];
};

const ROLES = ["MERCHANT_ADMIN", "MERCHANT_STAFF", "MERCHANT_CASHIER"];
const SCOPES = ["links", "payments", "wallets", "cashout", "applications", "pos", "tokens", "credentials", "users", "stats", "statements"];
// The portal groups map to the closed core authority catalogue. Sending the
// group names themselves is rejected by core (unknown authority) and would let
// the UI drift from the server-enforced vocabulary.
const AUTHORITY_GROUPS: Record<string, string[]> = {
    links: ["link:read", "link:write"],
    payments: ["payment:read"],
    wallets: ["wallet:create"],
    cashout: ["cashout:read", "cashout:request"],
    applications: ["application:manage"],
    pos: ["pos:manage"],
    tokens: ["token:manage"],
    credentials: ["credential:manage"],
    users: ["user:manage"],
    stats: ["merchant:read"],
    statements: ["merchant:read"],
    onboarding: ["onboarding:write"],
    disputes: ["dispute:respond"],
};
const AUTHORITY_GROUP_BY_VALUE = new Map<string, string>(
    Object.entries(AUTHORITY_GROUPS).flatMap(([group, authorities]) =>
        authorities.map((authority) => [authority, group] as [string, string]),
    ),
);
const expandAuthorities = (groups: string[]): string[] => [
    ...new Set(
        groups.flatMap((group) => AUTHORITY_GROUPS[group] ?? (group.includes(":") ? [group] : [])),
    ),
];
const authorityGroups = (
    authoritiesMap: Record<string, boolean> | string[] | null | undefined,
): string[] => {
    const enabled = Array.isArray(authoritiesMap)
        ? authoritiesMap.filter((authority): authority is string => typeof authority === "string")
        : Object.entries(authoritiesMap ?? {})
              .filter(([, value]) => !!value)
              .map(([authority]) => authority);
    return [...new Set(enabled.map((authority) => AUTHORITY_GROUP_BY_VALUE.get(authority) ?? authority))];
};

const TeamPage = dc(() => {
    const { t } = useLocale();
    const rows = ref<TeamMember[]>([]);
    const applications = ref<Array<{ id: string; name: string }>>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const search = ref<string | null>(null);

    const dialogOpen = ref(false);
    const editing = ref<TeamMember | null>(null);
    // A user row from an older edge does not carry `appScopeIds`. Remembering
    // whether the row actually had the field lets a save keep the existing
    // scopes instead of clearing them with an accidental empty array.
    const scopeLoaded = ref(false);
    const scopeDirty = ref(false);
    const form = ref({
        name: "",
        username: "",
        email: "",
        phone: "",
        password: "",
        status: "ACTIVE",
        role: "MERCHANT_STAFF",
        appScopeIds: [] as string[],
        authorities: [] as string[],
    });
    const actionLoading = ref(false);
    const formError = ref("");

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            const [response, appsResponse] = await Promise.all([
                api.get(urlsMap.usersList, {
                    params: { search: search.value || undefined },
                }),
                api.get(urlsMap.applicationsList, { params: { pageSize: 200 } }).catch(() => null),
            ]);
            const payload = response.data?.data ?? response.data ?? {};
            rows.value = payload.users ?? payload.rows ?? payload.items ?? [];
            const appsPayload = appsResponse?.data?.data ?? appsResponse?.data ?? {};
            const appsList = appsPayload.applications ?? appsPayload.rows ?? appsPayload.items ?? [];
            applications.value = appsList.map((a: any) => ({ id: String(a.id), name: a.name ?? String(a.id) }));
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            rows.value = [];
        } finally {
            loading.value = false;
        }
    };

    void load();

    const openDialog = (member: TeamMember | null) => {
        editing.value = member;
        formError.value = "";
        scopeLoaded.value = Array.isArray(member?.appScopeIds ?? member?.app_scope_ids);
        scopeDirty.value = false;
        form.value = {
            name: memberName(member) === "—" ? "" : memberName(member),
            username: member?.username ?? "",
            email: member?.email ?? "",
            phone: member?.phone ?? "",
            password: "",
            status: member?.status === "SUSPENDED" ? "SUSPENDED" : "ACTIVE",
            role: member?.role ?? "MERCHANT_STAFF",
            appScopeIds: memberScopeIds(member),
            authorities: authorityGroups(member?.authoritiesMap),
        };
        dialogOpen.value = true;
    };

    const save = async () => {
        actionLoading.value = true;
        formError.value = "";
        try {
            const authoritiesMap: Record<string, boolean> = {};
            for (const authority of expandAuthorities(form.value.authorities)) {
                authoritiesMap[authority] = true;
            }
            if (editing.value) {
                const payload: Record<string, unknown> = {
                    role: form.value.role,
                    status: form.value.status,
                    authoritiesMap,
                };
                if (form.value.name.trim().length >= 2) {
                    payload.fullName = form.value.name.trim();
                }
                // Only send `appScopeIds` when the field was readable or the
                // operator changed it; otherwise the PATCH would clear scopes
                // the list simply did not return.
                if (scopeLoaded.value || scopeDirty.value || form.value.appScopeIds.length > 0) {
                    payload.appScopeIds = form.value.appScopeIds;
                }
                await api.patch(urlsMap.userDetail(editing.value.id), payload);
            } else {
                await api.post(urlsMap.usersList, {
                    email: form.value.email,
                    ...(form.value.phone ? { phone: form.value.phone } : {}),
                    fullName: form.value.name,
                    ...(form.value.password ? { password: form.value.password } : {}),
                    role: form.value.role,
                    authoritiesMap,
                    ...(form.value.appScopeIds.length ? { appScopeIds: form.value.appScopeIds } : {}),
                });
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

    const applicationName = (id: string): string =>
        applications.value.find((application) => application.id === id)?.name ?? id;

    const scopeLabel = (row: TeamMember): string => {
        const scopes = memberScopeIds(row);
        if (!Array.isArray(row.appScopeIds ?? row.app_scope_ids)) {
            return t("All applications");
        }
        return scopes.length ? scopes.map(applicationName).join(", ") : t("All applications");
    };

    const headers: TableHeader<TeamMember>[] = [
        { key: "name", label: "Full Name", value: (row) => memberName(row) },
        { key: "username", label: "Username", value: (row) => row.username?.trim() || "—" },
        { key: "email", label: "Email", value: (row) => row.email ?? "—" },
        { key: "role", label: "Role", value: (row) => row.role ?? "—" },
        { key: "appScopeIds", label: "Scopes", value: (row) => scopeLabel(row) },
        {
            key: "authorities",
            label: "Authorities",
            value: (row) => authorityGroups(row.authoritiesMap).join(", ") || "—",
        },
        {
            key: "status",
            label: "Status",
            Value: ({ row }: { row: TeamMember }) => (
                <StatusBadge status={row.status ?? "—"} toneOverride={row.status === "ACTIVE" ? "success" : "warning"} />
            ),
        },
        {
            key: "actions",
            label: "Actions Column",
            Value: ({ row }: { row: TeamMember }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Edit"),
                        icon: "mdi-pencil-outline",
                        onClick: () => openDialog(row),
                    }}
                    items={[]}
                />
            ),
        },
    ];

    const submitDisabled = () =>
        (!editing.value && (!form.value.email.trim() || form.value.name.trim().length < 2 || form.value.password.trim().length < 10));

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Team & Roles")} subtitle={t("Merchant users, authorities, and access posture.")}>
                        <PgButton variant="tonal" onClick={() => openDialog(null)}>
                            {t("Invite Member")}
                        </PgButton>
                </PageHeader>

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <DataTable
                        title={t("Team & Roles")}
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
                modelValue={dialogOpen.value}
                onUpdate:modelValue={(v: any) => (dialogOpen.value = v)}
                title={editing.value ? t("Edit") : t("Invite Member")}
                size="md"
                loading={actionLoading.value}
                errorMessage={formError.value}
                onSubmit={() => void save()}
                v-slots={{
                    footer: () => (
                        <>
                            <PgButton variant="outlined" disabled={actionLoading.value} onClick={() => (dialogOpen.value = false)}>
                                {t("Cancel")}
                            </PgButton>
                            <PgButton
                                color="primary"
                                variant="flat"
                                {...{ type: "submit" }}
                                loading={actionLoading.value}
                                disabled={submitDisabled()}
                            >
                                {editing.value ? t("Save") : t("Invite Member")}
                            </PgButton>
                        </>
                    ),
                }}
            >
                <SectionFields title={t("Profile")}>
                    <FormField label={t("Full Name")} required style={{ minWidth: "200px" }}>
                        <PgTextField
                            modelValue={form.value.name}
                            onUpdate:modelValue={(v: string) => (form.value.name = v)}
                            hideDetails
                        />
                    </FormField>
                    {editing.value ? (
                        <FormField label={t("Status")} style={{ minWidth: "180px" }}>
                            <PgAutocomplete
                                items={["ACTIVE", "SUSPENDED"]}
                                modelValue={form.value.status}
                                onUpdate:modelValue={(v: string) => (form.value.status = v)}
                                hideDetails
                            />
                        </FormField>
                    ) : (
                        <FormField
                            label={t("Temporary password")}
                            hint={t("At least 10 characters.")}
                            required
                            style={{ minWidth: "200px" }}
                        >
                            <PgTextField
                                type="password"
                                modelValue={form.value.password}
                                onUpdate:modelValue={(v: string) => (form.value.password = v)}
                                hideDetails
                            />
                        </FormField>
                    )}
                    <FormField
                        label={t("Email")}
                        required={!editing.value}
                        hint={editing.value ? t("Cannot be changed here.") : undefined}
                        style={{ minWidth: "200px" }}
                    >
                        <PgTextField
                            modelValue={form.value.email}
                            onUpdate:modelValue={(v: string) => (form.value.email = v)}
                            disabled={!!editing.value}
                            hideDetails
                        />
                    </FormField>
                    <FormField
                        label={t("Phone")}
                        hint={editing.value ? t("Cannot be changed here.") : undefined}
                        style={{ minWidth: "180px" }}
                    >
                        <PgTextField
                            modelValue={form.value.phone}
                            onUpdate:modelValue={(v: string) => (form.value.phone = v)}
                            disabled={!!editing.value}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Role")} required style={{ minWidth: "220px" }}>
                        <PgAutocomplete
                            items={ROLES}
                            modelValue={form.value.role}
                            onUpdate:modelValue={(v: string) => (form.value.role = v)}
                            hideDetails
                        />
                    </FormField>
                </SectionFields>
                <SectionFields title={t("Authorities")}>
                    <FormField label={t("Application Scopes")} hint={t("Leave empty for all applications.")}>
                        <PgAutocomplete
                            items={applications.value.map((app) => ({ title: app.name, value: app.id }))}
                            modelValue={form.value.appScopeIds}
                            onUpdate:modelValue={(v: string[]) => {
                                form.value.appScopeIds = Array.isArray(v) ? v : [];
                                scopeDirty.value = true;
                            }}
                            multiple
                            chips
                            closable-chips
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Authorities")}>
                        <PgAutocomplete
                            items={Object.keys(AUTHORITY_GROUPS).map((scope) => ({ title: `${scope}.*`, value: scope }))}
                            modelValue={form.value.authorities}
                            onUpdate:modelValue={(v: string[]) => (form.value.authorities = v)}
                            multiple
                            chips
                            closable-chips
                            hideDetails
                        />
                    </FormField>
                </SectionFields>
            </FormModal>
        </ScreenContainer>
    );
});

export default TeamPage;
