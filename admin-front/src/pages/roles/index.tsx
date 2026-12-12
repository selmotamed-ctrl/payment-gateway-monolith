import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import { useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    PgAlert,
    PgAutocomplete,
    PgButton,
    PgCheckbox,
    PgTextField,
    PgStack,
    PgPage as ScreenContainer,
    PageHeader,
    MetricStrip,
    StatusBadge,
    MetaPill,
    EmptyState,
    FormChecklist,
    FormField,
    FormModal,
    PgAuthorityMatrix,
    SlideOverDrawer,
    ApiTable,
    TableRowActions,
} from "@pg/ui";
import type { MetricItem, TableHeader } from "@pg/ui";
import { urlsMap } from "@/constants/urlsMap";
import { hasOneOfAuthorities } from "@/state/user";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { showConfirm } from "@/utils/confirm";
import { xlsxUIPipeline } from "@/utils/xlsx";
import {
    archiveRole,
    authorityCatalog,
    deleteRole,
    fetchAuthorityHolders,
    fetchRole,
    fetchRoleExport,
    fetchRoleSummary,
    loadRoles,
    type AuthorityCatalog,
    type Role,
    type RoleDetail,
    type RoleHolderResponse,
    type RoleSummary,
} from "@/api/roles";
import { localizeAuthorityCatalog as localize } from "@/constants/i18n/roles";

type TableHook = {
    reset: () => void;
    refresh: (props: { queryParams?: Record<string, unknown>; nextSkip?: number }) => Promise<void>;
    refreshAsIs: () => void;
};

type CompareMode = "inspect" | "compare" | "holders" | null;

const systemLabel = (role: Role, t: (key: string) => string) =>
    role.isSystem ? t("System") : t("Custom");
const TRACKS = ["GATEWAY_ADMIN", "SECURITY_ADMIN", "FINANCE", "OPERATOR", "COMPLIANCE", "MLRO", "SUPPORT"];
const ARCHIVE_CHECKS = [
    { key: "SCOPE_VERIFIED", label: "Role scope and use case verified" },
    { key: "LEAST_PRIVILEGE_REVIEWED", label: "Least privilege reviewed" },
    { key: "SOD_WARNINGS_REVIEWED", label: "Segregation-of-duties warnings reviewed" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to grant these permissions confirmed" },
] as const;

const RolesPage = dc(() => {
    const { t, current } = useLocale();
    const router = useRouter();
    const canWrite = computed(() => hasOneOfAuthorities(["role:write", "security:write"]));

    const summary = ref<RoleSummary | null>(null);
    const catalog = ref<AuthorityCatalog | null>(null);
    const roles = ref<Role[]>([]);
    const hook = ref<TableHook | null>(null);

    const statusFilter = ref<string | null>(null);
    const typeFilter = ref<string | null>(null);
    const trackFilter = ref<string | null>(null);

    const archiveTarget = ref<{ role: Role; unarchive: boolean } | null>(null);
    const archiveReason = ref("");
    const archiveChecklist = ref<Record<string, boolean>>({});
    const archiveError = ref("");
    const archiving = ref(false);

    const inspectOpen = ref(false);
    const inspectLoading = ref(false);
    const inspectError = ref("");
    const detail = ref<RoleDetail | null>(null);
    const drawer = ref<CompareMode>(null);

    const compareIds = ref<string[]>([]);
    const compareDifferences = ref(true);
    const compareRows = computed(() => {
        const selected = roles.value.filter((role) => compareIds.value.includes(role.id));
        if (!catalog.value || selected.length === 0) return [];
        const groups = localizedGroups.value;
        return groups
            .map((group: any) => {
                const allRows = group.authorities.map((authority: any) => {
                    const cells = selected.map((role) => (role.authorityKeys || []).includes(authority.key));
                    return {
                        authority,
                        cells,
                        any: cells.some(Boolean),
                        differs: selected.length > 1 ? cells.some((cell) => cell !== cells[0]) : cells.some(Boolean),
                    };
                });
                return {
                    group,
                    rows: compareDifferences.value ? allRows.filter((row: any) => row.differs) : allRows,
                };
            })
            .filter((entry: any) => entry.rows.length > 0);
    });
    const compareColumns = computed(() => roles.value.filter((role) => compareIds.value.includes(role.id)));

    const holderKey = ref<string>("");
    const holderLoading = ref(false);
    const holderError = ref("");
    const holders = ref<RoleHolderResponse | null>(null);

    const localizedGroups = computed<any[]>(() => {
        if (!catalog.value) return [];
        return localize(catalog.value.groups, current.value, t, catalog.value.authorities);
    });

    const localizedCatalogForMatrix = computed(() => localizedGroups.value);

    const metricItems = computed<MetricItem[]>(() => {
        const value = summary.value;
        if (!value) return [];
        return [
            { label: t("Roles"), value: String(value.total) },
            { label: t("System"), value: String(value.system) },
            { label: t("Custom"), value: String(value.custom) },
            { label: t("Direct grants"), value: String(value.usersWithDirectOverrides) },
            { label: t("Pending approval"), value: String(value.pendingApprovals) },
        ] as MetricItem[];
    });

    const loadSummary = async () => {
        try {
            summary.value = await fetchRoleSummary();
        } catch (error) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
        }
    };

    const loadCatalog = async (force = false) => {
        try {
            catalog.value = await authorityCatalog(force);
        } catch (error) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
        }
    };

    const loadRolesForPickers = async () => {
        try {
            roles.value = await loadRoles();
        } catch {
            /* the table still works; pickers are optional */
        }
    };

    onMounted(async () => {
        await Promise.all([loadSummary(), loadCatalog(), loadRolesForPickers()]);
    });

    const refreshAll = () => {
        hook.value?.refreshAsIs();
        void loadSummary();
        void loadCatalog(true);
        void loadRolesForPickers();
    };

    const openInspect = async (role: Role) => {
        drawer.value = "inspect";
        inspectOpen.value = true;
        inspectLoading.value = true;
        inspectError.value = "";
        detail.value = null;
        try {
            detail.value = await fetchRole(role.id);
        } catch (error) {
            inspectError.value = extractApiErrorMessage(error);
        } finally {
            inspectLoading.value = false;
        }
    };

    const closeDrawer = () => {
        inspectOpen.value = false;
        drawer.value = null;
        detail.value = null;
        holders.value = null;
        compareIds.value = [];
    };

    const openCompare = async () => {
        await loadRolesForPickers();
        drawer.value = "compare";
        inspectOpen.value = true;
        compareIds.value = roles.value.slice(0, 2).map((role) => role.id);
    };

    const openHolders = () => {
        drawer.value = "holders";
        inspectOpen.value = true;
        holderKey.value = "";
        holders.value = null;
    };

    const lookupHolders = async (key: string | null) => {
        holderKey.value = key || "";
        holders.value = null;
        if (!key) return;
        holderLoading.value = true;
        holderError.value = "";
        try {
            holders.value = await fetchAuthorityHolders(key);
        } catch (error) {
            holderError.value = extractApiErrorMessage(error);
        } finally {
            holderLoading.value = false;
        }
    };

    const exportMatrix = async () => {
        try {
            const rows = await fetchRoleExport();
            const lines = ["role,slug,type,governance_track,status,version,authorities"];
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            for (const row of rows) {
                lines.push(
                    [
                        row.role,
                        row.slug,
                        row.type,
                        row.governanceTrack ?? "Flexible",
                        row.status,
                        row.version,
                        (row.authorities as string[]).join(" "),
                    ]
                        .map(escape)
                        .join(","),
                );
            }
            await xlsxUIPipeline.downloadXlsxFromCsvLines({
                title: `access-role-matrix-${new Date().toISOString().slice(0, 10)}.xlsx`,
                lines,
            });
            showSnackBar({ type: "success", message: t("Export matrix (XLSX)") });
        } catch (error) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
        }
    };

    const openArchiveModal = (role: Role, unarchive = false) => {
        archiveTarget.value = { role, unarchive };
        archiveReason.value = "";
        archiveChecklist.value = {};
        archiveError.value = "";
    };

    const submitArchive = async () => {
        const target = archiveTarget.value;
        if (!target) return;
        archiveError.value = "";
        if (archiveReason.value.trim().length < 3) {
            archiveError.value = t("Reason");
            return;
        }
        if (!ARCHIVE_CHECKS.every((check) => archiveChecklist.value[check.key])) {
            archiveError.value = t("Complete the checklist");
            return;
        }
        archiving.value = true;
        try {
            const checklist = Object.entries(archiveChecklist.value)
                .filter(([, value]) => value)
                .map(([key]) => key);
            await archiveRole(target.role.id, {
                action: target.unarchive ? "UNARCHIVE" : "ARCHIVE",
                reason: archiveReason.value.trim(),
                checklist,
            });
            archiveTarget.value = null;
            showSnackBar({ type: "success", message: t("Pending approval") });
            refreshAll();
        } catch (error) {
            archiveError.value = extractApiErrorMessage(error);
        } finally {
            archiving.value = false;
        }
    };

    const remove = async (role: Role) => {
        const confirmed = await showConfirm({
            title: t("Delete unused access role"),
            message: `${role.name} (${role.slug})`,
            type: "error",
            requireText: role.slug,
        });
        if (!confirmed) return;
        try {
            await deleteRole(role.id);
            showSnackBar({ type: "success", message: t("Pending approval") });
            refreshAll();
        } catch (error) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
        }
    };

    const headers = computed<TableHeader<Role>[]>(() => ([
        {
            key: "name",
            label: t("Role"),
            value: (row) => row.name,
            Value: ({ row }: { row: Role }) => (
                <div style={{ display: "flex", flexDirection: "column", gap: "1px" }}>
                    <strong>{row.name}</strong>
                    <code style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>{row.slug}</code>
                    {row.description ? <span style={{ fontSize: "11px", color: "var(--pg-ink-faint)" }}>{row.description}</span> : null}
                </div>
            ),
        },
        {
            key: "type",
            label: t("Type"),
            value: (row) => systemLabel(row, t),
        },
        {
            key: "governanceTrack",
            label: t("Governance track"),
            value: (row) => row.governanceTrack || t("Flexible"),
        },
        {
            key: "authorityCount",
            label: t("Authorities"),
            value: (row) => `${row.authorityCount ?? 0}`,
        },
        {
            key: "assignedUserCount",
            label: t("Assigned users"),
            value: (row) => `${row.assignedUserCount ?? 0}`,
            Value: ({ row }: { row: Role }) => (
                <PgButton
                    size="sm"
                    variant="text"
                    onClick={() => router.push({ name: "AdminUsers", query: { roleId: row.id } })}
                >
                    {String(row.assignedUserCount ?? 0)}
                </PgButton>
            ),
        },
        {
            key: "status",
            label: t("Status"),
            value: (row) => (row.pendingApprovalId ? `${row.status} · ${t("Pending approval")}` : row.status),
            Value: ({ row }: { row: Role }) => (
                <div style={{ display: "flex", gap: "4px", flexWrap: "wrap", alignItems: "center" }}>
                    <StatusBadge status={row.status} />
                    <MetaPill size="x-small" variant="tonal">{`v${row.version}`}</MetaPill>
                    {row.pendingApprovalId ? <MetaPill size="x-small" variant="tonal">{t("Pending approval")}</MetaPill> : null}
                </div>
            ),
        },
        {
            key: "updatedAt",
            label: t("Changed"),
            format: "date",
            value: (row) => row.updatedAt,
        },
        {
            key: "actions",
            label: "Actions",
            sortable: false,
            Value: ({ row }: { row: Role }) => (
                <TableRowActions
                    primaryAction={
                        canWrite.value
                            ? {
                                  label: t("Edit role"),
                                  icon: "mdi-pencil-outline",
                                  onClick: () => void router.push({ name: "AdminRoleDetail", params: { id: row.id } }),
                              }
                            : {
                                  label: t("Inspect"),
                                  icon: "mdi-eye-outline",
                                  onClick: () => void openInspect(row),
                              }
                    }
                    items={[
                        {
                            key: "inspect",
                            label: t("Inspect"),
                            icon: "mdi-eye-outline",
                            onClick: () => void openInspect(row),
                        },
                        {
                            key: "edit",
                            label: t("Edit role"),
                            icon: "mdi-pencil-outline",
                            hidden: !canWrite.value,
                            onClick: () => void router.push({ name: "AdminRoleDetail", params: { id: row.id } }),
                        },
                        {
                            key: "duplicate",
                            label: t("Duplicate as template"),
                            icon: "mdi-content-copy",
                            hidden: !canWrite.value,
                            onClick: () => void router.push({ name: "AdminRoleCreate", query: { template: row.id } }),
                        },
                        {
                            key: "users",
                            label: t("Assigned users"),
                            icon: "mdi-account-group-outline",
                            onClick: () => void router.push({ name: "AdminUsers", query: { roleId: row.id } }),
                        },
                        {
                            key: "open-approval",
                            label: t("Open approval"),
                            icon: "mdi-file-compare",
                            hidden: !row.pendingApprovalId,
                            onClick: () => void router.push({ name: "Approvals", query: { open: row.pendingApprovalId! } }),
                        },
                        {
                            key: "archive",
                            label: t("Archive"),
                            icon: "mdi-archive-arrow-down-outline",
                            hidden: !canWrite.value || row.isSystem || row.status !== "ACTIVE" || Boolean(row.pendingApprovalId),
                            dividerBefore: true,
                            onClick: () => openArchiveModal(row, false),
                        },
                        {
                            key: "unarchive",
                            label: t("Unarchive"),
                            icon: "mdi-archive-arrow-up-outline",
                            hidden: !canWrite.value || row.isSystem || row.status !== "ARCHIVED" || Boolean(row.pendingApprovalId),
                            dividerBefore: true,
                            onClick: () => openArchiveModal(row, true),
                        },
                        {
                            key: "delete",
                            label: t("Delete"),
                            icon: "mdi-delete-outline",
                            danger: true,
                            hidden:
                                !canWrite.value ||
                                row.isSystem ||
                                (row.assignedUserCount ?? 0) > 0 ||
                                Boolean(row.pendingApprovalId),
                            dividerBefore: !row.isSystem,
                            onClick: () => void remove(row),
                        },
                    ]}
                />
            ),
        },
    ] as TableHeader<Role>[]));

    const inspectBody = () =>
        inspectLoading.value ? (
            <div class="pg-auth-empty">{t("Loading...")}</div>
        ) : inspectError.value ? (
            <PgAlert type="error">{inspectError.value}</PgAlert>
        ) : detail.value ? (
            <PgStack gap="md">
                <div class="pg-auth-diff__banner">
                    <strong>{detail.value.name}</strong> · <code>{detail.value.slug}</code>
                    {detail.value.governanceTrack ? ` · ${detail.value.governanceTrack}` : ""} · {detail.value.status}
                    {` · v${detail.value.version}`}
                </div>
                {detail.value.description ? <PgAlert type="info">{detail.value.description}</PgAlert> : null}
                {detail.value.pendingApprovalId ? (
                    <PgAlert type="warning">
                        <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                            <span>{t("This role has a pending approval request")}</span>
                            <PgButton
                                size="sm"
                                variant="tonal"
                                onClick={() => router.push({ name: "Approvals", query: { open: detail.value!.pendingApprovalId! } })}
                            >
                                {t("Open approval")}
                            </PgButton>
                        </div>
                    </PgAlert>
                ) : null}
                <PgAuthorityMatrix
                    catalog={localizedCatalogForMatrix.value}
                    mode="role"
                    modelValue={detail.value.authorities}
                    readonly
                    density="compact"
                    showTechnicalKeys
                />
                <div class="pg-auth-diff__section">
                    <div class="pg-auth-diff__head"><span>{t("Assigned users")}</span><span>{detail.value.assignedUserCount ?? detail.value.assignedUsers.length}</span></div>
                    <div class="pg-auth-diff__body">
                        {detail.value.assignedUsers.length === 0 ? (
                            <div class="pg-auth-diff__empty">{t("No records yet")}</div>
                        ) : (
                            detail.value.assignedUsers.map((user) => (
                                <div class="pg-auth-diff__row" key={user.id}>
                                    <span class="pg-auth-diff__title">
                                        <PgButton
                                            size="sm"
                                            variant="text"
                                            onClick={() => router.push({ name: "AdminUserDetail", params: { id: user.id } })}
                                        >
                                            {user.email}
                                        </PgButton>
                                    </span>
                                    <MetaPill size="x-small">{user.role}</MetaPill>
                                </div>
                            ))
                        )}
                    </div>
                </div>
                <div style={{ display: "flex", gap: "8px", flexWrap: "wrap" }}>
                    {canWrite.value ? (
                        <PgButton variant="primary" onClick={() => router.push({ name: "AdminRoleDetail", params: { id: detail.value!.id } })}>
                            {t("Edit role")}
                        </PgButton>
                    ) : null}
                    {canWrite.value ? (
                        <PgButton
                            variant="tonal"
                            prependIcon="mdi-content-copy"
                            onClick={() => router.push({ name: "AdminRoleCreate", query: { template: detail.value!.id } })}
                        >
                            {t("Duplicate as template")}
                        </PgButton>
                    ) : null}
                    {canWrite.value && !detail.value.isSystem && !detail.value.pendingApprovalId ? (
                        <PgButton
                            variant="tonal"
                            prependIcon={detail.value.status === "ARCHIVED" ? "mdi-archive-arrow-up-outline" : "mdi-archive-arrow-down-outline"}
                            onClick={() => openArchiveModal(detail.value!, detail.value!.status === "ARCHIVED")}
                        >
                            {detail.value.status === "ARCHIVED" ? t("Unarchive") : t("Archive")}
                        </PgButton>
                    ) : null}
                    {canWrite.value &&
                    !detail.value.isSystem &&
                    !detail.value.pendingApprovalId &&
                    (detail.value.assignedUserCount ?? detail.value.assignedUsers.length) === 0 ? (
                        <PgButton variant="outlined-danger" prependIcon="mdi-delete-outline" onClick={() => void remove(detail.value!)}>
                            {t("Delete")}
                        </PgButton>
                    ) : null}
                </div>
            </PgStack>
        ) : (
            <EmptyState title={t("Role")} />
        );

    const compareDrawerBody = () => (
        <PgStack gap="md">
            <PgAutocomplete
                multiple
                items={roles.value.map((role) => ({ title: `${role.name} · ${role.slug}`, value: role.id }))}
                modelValue={compareIds.value}
                onUpdate:modelValue={(value: string[]) => (compareIds.value = value || [])}
                label={t("Compare roles")}
            />
            <PgCheckbox
                modelValue={compareDifferences.value}
                onUpdate:modelValue={(value: boolean | null) => (compareDifferences.value = value === true)}
                density="compact"
                hideDetails
                label={t("Show differences only")}
            />
            {compareRows.value.length === 0 ? (
                <EmptyState title={t("Compare roles")} />
            ) : (
                compareRows.value.map((entry: any) => (
                    <div class="pg-auth-diff__section" key={entry.group.id}>
                        <div class="pg-auth-diff__head">
                            <span>{entry.group.title}</span>
                            <span>{compareColumns.value.map((role) => role.name).join(" · ")}</span>
                        </div>
                        <div class="pg-auth-diff__body">
                            {entry.rows.map((row: any) => (
                                <div class="pg-auth-diff__row" key={row.authority.key}>
                                    <span class="pg-auth-diff__title">{row.authority.title}</span>
                                    {row.cells.map((present: boolean, index: number) => (
                                        <MetaPill key={index} size="x-small" variant={present ? "tonal" : "text"}>
                                            {present ? "✓" : "—"}
                                        </MetaPill>
                                    ))}
                                </div>
                            ))}
                        </div>
                    </div>
                ))
            )}
        </PgStack>
    );

    const holdersBody = () => (
        <PgStack gap="md">
            <PgAutocomplete
                items={(catalog.value?.authorities || []).map((authority) => ({
                    title: `${authority.title} · ${authority.key}`,
                    value: authority.key,
                }))}
                modelValue={holderKey.value || null}
                onUpdate:modelValue={(value: string | null) => void lookupHolders(value)}
                label={t("Who holds this authority?")}
                searchable
            />
            {holderLoading.value ? <div class="pg-auth-empty">{t("Loading...")}</div> : null}
            {holderError.value ? <PgAlert type="error">{holderError.value}</PgAlert> : null}
            {holders.value ? (
                <PgStack gap="md">
                    <div class="pg-auth-diff__section">
                        <div class="pg-auth-diff__head"><span>{t("Roles")}</span><span>{holders.value.roles.length}</span></div>
                        <div class="pg-auth-diff__body">
                            {holders.value.roles.map((role) => (
                                <div class="pg-auth-diff__row" key={role.id}>
                                    <span class="pg-auth-diff__title">{role.name}</span>
                                    <MetaPill size="x-small">{role.isSystem ? t("System") : t("Custom")}</MetaPill>
                                </div>
                            ))}
                        </div>
                    </div>
                    <div class="pg-auth-diff__section">
                        <div class="pg-auth-diff__head"><span>{t("Assigned users")}</span><span>{holders.value.users.length}</span></div>
                        <div class="pg-auth-diff__body">
                            {holders.value.users.map((user) => (
                                <div class="pg-auth-diff__row" key={user.id}>
                                    <span class="pg-auth-diff__title">{user.email}</span>
                                    <span class="pg-auth-diff__desc">
                                        {user.isDirect ? t("Direct Grant") : `${t("From")}: ${user.viaRoles.join(", ") || "—"}`}
                                    </span>
                                </div>
                            ))}
                        </div>
                    </div>
                </PgStack>
            ) : null}
        </PgStack>
    );

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={t("Roles")}
                    subtitle={t("Staff accounts, reusable access roles and direct authority overrides.")}
                    badge={t("Roles and access")}
                    badgeTone="info"
                >
                    <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={refreshAll}>{t("Refresh")}</PgButton>
                    <PgButton variant="tonal" prependIcon="mdi-account-search-outline" onClick={openHolders}>
                        {t("Who holds this authority?")}
                    </PgButton>
                    <PgButton variant="tonal" prependIcon="mdi-compare-horizontal" onClick={openCompare}>
                        {t("Compare roles")}
                    </PgButton>
                    <PgButton variant="tonal" prependIcon="mdi-file-excel-outline" onClick={exportMatrix}>
                        {t("Export matrix (XLSX)")}
                    </PgButton>
                    {canWrite.value ? (
                        <PgButton variant="primary" prependIcon="mdi-shield-plus-outline" onClick={() => router.push({ name: "AdminRoleCreate" })}>
                            {t("Create role")}
                        </PgButton>
                    ) : null}
                </PageHeader>

                {metricItems.value.length > 0 ? <MetricStrip items={metricItems.value} /> : null}

                <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))", gap: "12px" }}>
                    <PgAutocomplete
                        items={[
                            { title: t("Active"), value: "ACTIVE" },
                            { title: t("Archived"), value: "ARCHIVED" },
                        ]}
                        clearable
                        modelValue={statusFilter.value}
                        onUpdate:modelValue={(value: string | null) => {
                            statusFilter.value = value;
                            hook.value?.refreshAsIs();
                        }}
                        label={t("Status")}
                    />
                    <PgAutocomplete
                        items={[
                            { title: t("System"), value: "true" },
                            { title: t("Custom"), value: "false" },
                        ]}
                        clearable
                        modelValue={typeFilter.value}
                        onUpdate:modelValue={(value: string | null) => {
                            typeFilter.value = value;
                            hook.value?.refreshAsIs();
                        }}
                        label={t("Type")}
                    />
                    <PgAutocomplete
                        items={[...TRACKS]}
                        clearable
                        modelValue={trackFilter.value}
                        onUpdate:modelValue={(value: string | null) => {
                            trackFilter.value = value;
                            hook.value?.refreshAsIs();
                        }}
                        label={t("Governance track")}
                    />
                </div>

                <ApiTable<Role>
                    title={t("Access roles")}
                    url={urlsMap.rolesList}
                    localSearch={false}
                    xlsx={false}
                    numberOfItemsPerPage={25}
                    headers={headers.value}
                    apiDataExtractor={(data) => ((data as { roles?: Role[] }).roles ?? []) as Role[]}
                    apiTotalExtractor={(data) => Number((data as { total?: number }).total ?? 0)}
                    setRefreshHook={(value) => (hook.value = value as TableHook)}
                    clearRefreshHook={() => (hook.value = null)}
                    onRefresh={(table, refresh) => {
                        void refresh({
                            queryParams: {
                                page: table.page,
                                pageSize: (table as any).pageSize ?? 25,
                                ...(table.search ? { search: table.search } : {}),
                                ...(statusFilter.value ? { status: statusFilter.value } : {}),
                                ...(typeFilter.value ? { isSystem: typeFilter.value } : {}),
                                ...(trackFilter.value ? { governanceTrack: trackFilter.value } : {}),
                                ...(table.sortKey ? { sortKey: table.sortKey, sortDirection: table.sortDirection } : {}),
                            },
                        });
                    }}
                />

                <SlideOverDrawer
                    modelValue={inspectOpen.value}
                    onUpdate:modelValue={(open: boolean) => {
                        if (!open) closeDrawer();
                    }}
                    title={drawer.value === "compare" ? t("Compare roles") : drawer.value === "holders" ? t("Who holds this authority?") : t("Role workspace")}
                    width={drawer.value === "compare" ? 960 : 760}
                    v-slots={{
                        default: () => (drawer.value === "compare" ? compareDrawerBody() : drawer.value === "holders" ? holdersBody() : inspectBody()),
                    }}
                />

                <FormModal
                    modelValue={Boolean(archiveTarget.value)}
                    onUpdate:modelValue={(open: boolean) => {
                        if (!open) archiveTarget.value = null;
                    }}
                    title={archiveTarget.value?.unarchive ? t("Unarchive") : t("Archive")}
                    subtitle={archiveTarget.value ? `${archiveTarget.value.role.name} (${archiveTarget.value.role.slug})` : ""}
                    size="md"
                    loading={archiving.value}
                    submitLabel={t("Submit for approval")}
                    onSubmit={submitArchive}
                >
                    <PgStack gap="md">
                        {archiveError.value ? <PgAlert type="error">{archiveError.value}</PgAlert> : null}
                        <FormField label={archiveTarget.value?.unarchive ? t("Reason for unarchival") : t("Reason for archival")}>
                            <PgTextField
                                modelValue={archiveReason.value}
                                onUpdate:modelValue={(value: string) => (archiveReason.value = value)}
                                disabled={archiving.value}
                            />
                        </FormField>
                        <FormChecklist
                            checks={ARCHIVE_CHECKS.map((check) => ({ key: check.key, label: t(check.label) }))}
                            modelValue={archiveChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (archiveChecklist.value = value)}
                            title={t("Change review")}
                            complete={ARCHIVE_CHECKS.every((check) => archiveChecklist.value[check.key])}
                            show
                        />
                    </PgStack>
                </FormModal>
            </PgStack>
        </ScreenContainer>
    );
}, { rerender: true });

export default RolesPage;
