import { computed, onMounted, ref, watch } from "vue";
import { dc } from "@/utils/dc";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    PgAlert,
    PgAutocomplete,
    PgButton,
    PgTextField,
    PgSwitch,
    PgStack,
    PgPage as ScreenContainer,
    PageHeader,
    SurfaceCard,
    FormField,
    FormChecklist,
    FormModal,
    PgAuthorityMatrix,
    PgAuthorityDiff,
    PgSegmentedTabs,
    StatusBadge,
    MetaPill,
    EmptyState,
    JsonValueCell,
} from "@pg/ui";
import {
    archiveRole,
    authorityCatalog,
    createRole,
    deleteRole,
    fetchRole,
    loadRoles,
    patchRole,
    type AuthorityCatalog,
    type Role,
    type RoleDetail,
    type SodWarning,
} from "@/api/roles";
import { localizeAuthorityCatalog } from "@/constants/i18n/roles";
import { showSnackBar } from "@/utils/snackBar";
import { showConfirm } from "@/utils/confirm";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { hasOneOfAuthorities } from "@/state/user";

const TRACKS = ["GATEWAY_ADMIN", "SECURITY_ADMIN", "FINANCE", "OPERATOR", "COMPLIANCE", "MLRO", "SUPPORT"];

const ROLE_CHECKS = [
    { key: "SCOPE_VERIFIED", label: "Role scope and use case verified" },
    { key: "LEAST_PRIVILEGE_REVIEWED", label: "Least privilege reviewed" },
    { key: "SOD_WARNINGS_REVIEWED", label: "Segregation-of-duties warnings reviewed" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to grant these permissions confirmed" },
] as const;
const slugify = (value: string) =>
    value
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "_")
        .replace(/^_+|_+$/g, "")
        .slice(0, 64);

const sodFor = (keys: string[], rules: AuthorityCatalog["sodRules"]): SodWarning[] => {
    const has = (key: string) => keys.includes(key);
    const any = (list: string[]) => list.some(has);
    const warnings: SodWarning[] = [];
    const push = (code: string, authorities: string[]) => {
        const rule = rules.find((entry) => entry.code === code);
        if (rule) {
            warnings.push({
                code: rule.code,
                severity: rule.severity === "danger" ? "danger" : "warning",
                title: rule.title,
                description: rule.description,
                authorities,
            });
        }
    };
    if (any(["finance:write", "commission:write", "reconciliation:write"]) && has("approval:check")) {
        push("SOD_FINANCE_MAKER_CHECKER", ["finance:write", "commission:write", "reconciliation:write", "approval:check"]);
    }
    if (has("aml:write") && (has("aml:release") || has("report:approve"))) {
        push("SOD_AML_INVESTIGATOR_MLRO", ["aml:write", "aml:release", "report:approve"]);
    }
    if (has("security:write") && has("system:storage:legal-hold")) {
        push("SOD_SECURITY_LEGAL_HOLD", ["security:write", "system:storage:legal-hold"]);
    }
    if (has("*")) push("SOD_WILDCARD_GRANT", ["*"]);
    return warnings;
};

export const RoleWorkspace = dc((props: { roleId?: string | null }) => {
    const { t, current } = useLocale();
    const route = useRoute();
    const router = useRouter();
    const editing = computed(() => Boolean(props.roleId));
    const canWrite = computed(() => hasOneOfAuthorities(["role:write", "security:write"]));

    const catalog = ref<AuthorityCatalog | null>(null);
    const role = ref<RoleDetail | null>(null);
    const templates = ref<Role[]>([]);
    const templateId = ref<string | null>(null);
    const loading = ref(true);
    const saving = ref(false);
    const error = ref("");
    const notice = ref<{ approvalRequestId: string } | null>(null);
    const activeTab = ref<"authorities" | "users" | "audit">("authorities");

    const archiveOpen = ref(false);
    const archiving = ref(false);
    const archiveReason = ref("");
    const archiveChecklist = ref<Record<string, boolean>>({});
    const archiveError = ref("");

    const name = ref("");
    const slug = ref("");
    const slugTouched = ref(false);
    const description = ref("");
    const track = ref<string>("");
    const isMaker = ref(false);
    const isChecker = ref(false);
    const authorities = ref<string[]>([]);
    const baseline = ref<string[]>([]);
    const reason = ref("");
    const checklist = ref<Record<string, boolean>>({});

    const hasPendingApproval = computed(() => Boolean(role.value?.pendingApprovalId));
    const formDisabled = computed(() => saving.value || !canWrite.value || hasPendingApproval.value);

    const groups = computed(() =>
        catalog.value
            ? localizeAuthorityCatalog(catalog.value.groups, current.value, t, catalog.value.authorities)
            : [],
    );

    const sodWarnings = computed(() => sodFor(authorities.value, catalog.value?.sodRules || []));

    const governanceChanges = computed(() => {
        if (!role.value) {
            return {
                governanceTrack: track.value || null,
                defaultIsMaker: isMaker.value,
                defaultIsChecker: isChecker.value,
            };
        }
        const changes: Record<string, unknown> = {};
        if ((role.value.governanceTrack || "") !== (track.value || "")) changes.governanceTrack = track.value || null;
        if (role.value.defaultIsMaker !== isMaker.value) changes.defaultIsMaker = isMaker.value;
        if (role.value.defaultIsChecker !== isChecker.value) changes.defaultIsChecker = isChecker.value;
        if (role.value.name !== name.value) changes.name = name.value;
        if (role.value.slug !== slug.value) changes.slug = slug.value;
        if (role.value.description !== description.value) changes.description = description.value;
        return changes;
    });

    const checklistComplete = computed(() => ROLE_CHECKS.every((check) => checklist.value[check.key]));
    const roleChecks = computed(() => ROLE_CHECKS.map((check) => ({ key: check.key, label: t(check.label) })));

    const load = async () => {
        loading.value = true;
        error.value = "";
        try {
            catalog.value = await authorityCatalog(true);
            templates.value = await loadRoles();
            if (props.roleId) {
                const detail = await fetchRole(props.roleId);
                role.value = detail;
                name.value = detail.name;
                slug.value = detail.slug;
                description.value = detail.description || "";
                track.value = detail.governanceTrack || "";
                isMaker.value = detail.defaultIsMaker;
                isChecker.value = detail.defaultIsChecker;
                authorities.value = [...detail.authorities];
                baseline.value = [...detail.authorities];
            } else {
                role.value = null;
                templateId.value = null;
                name.value = "";
                slug.value = "";
                slugTouched.value = false;
                description.value = "";
                track.value = "";
                isMaker.value = false;
                isChecker.value = false;
                authorities.value = [];
                baseline.value = [];
            }
        } catch (caught) {
            error.value = extractApiErrorMessage(caught);
        } finally {
            loading.value = false;
        }
    };

    watch(
        () => props.roleId,
        () => {
            activeTab.value = "authorities";
            notice.value = null;
            error.value = "";
            reason.value = "";
            checklist.value = {};
            void load();
        },
    );
    const applyTemplate = (id: string | null) => {
        templateId.value = id;
        if (!id) return;
        const source = templates.value.find((entry) => entry.id === id);
        if (!source) return;
        void fetchRole(id)
            .then((detail) => {
                authorities.value = [...detail.authorities];
                description.value = detail.description || "";
                track.value = detail.governanceTrack || "";
                isMaker.value = detail.defaultIsMaker;
                isChecker.value = detail.defaultIsChecker;
                if (!name.value.trim()) {
                    const copyName = `Copy of ${detail.name}`;
                    name.value = copyName;
                    if (!slugTouched.value) slug.value = slugify(copyName);
                }
            })
            .catch((caught) => {
                showSnackBar({ type: "error", message: extractApiErrorMessage(caught) });
            });
    };

    onMounted(async () => {
        await load();
        if (!props.roleId && typeof route.query.template === "string" && route.query.template) {
            applyTemplate(route.query.template);
        }
    });

    const onName = (value: string) => {
        name.value = value;
        if (!editing.value && !slugTouched.value) slug.value = slugify(value);
    };

    const submit = async () => {
        error.value = "";
        if (!canWrite.value) {
            error.value = t("Read-only");
            return;
        }
        if (hasPendingApproval.value) {
            error.value = t("This role already has a pending approval request.");
            return;
        }
        if (!name.value.trim()) {
            error.value = t("Role name");
            return;
        }
        if (!checklistComplete.value) {
            error.value = t("Complete the checklist");
            return;
        }
        if (reason.value.trim().length < 3) {
            error.value = t("Reason");
            return;
        }
        saving.value = true;
        try {
            const payload: Record<string, unknown> = {
                name: name.value.trim(),
                description: description.value.trim(),
                governanceTrack: track.value || null,
                defaultIsMaker: isMaker.value,
                defaultIsChecker: isChecker.value,
                authorities: authorities.value,
                reason: reason.value.trim(),
                checklist: Object.entries(checklist.value)
                    .filter(([, value]) => value)
                    .map(([key]) => key),
            };
            if (!editing.value) {
                payload.slug = slug.value || slugify(name.value);
                const result = await createRole(payload);
                notice.value = result;
                reason.value = "";
                checklist.value = {};
                showSnackBar({ type: "success", message: t("Pending approval") });
            } else if (role.value) {
                if (!role.value.isSystem && slug.value && slug.value !== role.value.slug) {
                    payload.slug = slug.value;
                }
                payload.baseVersion = role.value.version;
                const result = await patchRole(role.value.id, payload);
                notice.value = result;
                reason.value = "";
                checklist.value = {};
                showSnackBar({ type: "success", message: t("Pending approval") });
                await load();
            }
        } catch (caught) {
            error.value = extractApiErrorMessage(caught);
        } finally {
            saving.value = false;
        }
    };

    const openArchiveModal = () => {
        if (!role.value) return;
        archiveReason.value = "";
        archiveChecklist.value = {};
        archiveError.value = "";
        archiveOpen.value = true;
    };

    const submitArchive = async () => {
        if (!role.value) return;
        archiveError.value = "";
        if (archiveReason.value.trim().length < 3) {
            archiveError.value = t("Reason");
            return;
        }
        const checked = Object.entries(archiveChecklist.value)
            .filter(([, value]) => value)
            .map(([key]) => key);
        if (!ROLE_CHECKS.every((check) => archiveChecklist.value[check.key])) {
            archiveError.value = t("Complete the checklist");
            return;
        }
        archiving.value = true;
        try {
            const unarchive = role.value.status === "ARCHIVED";
            const result = await archiveRole(role.value.id, {
                action: unarchive ? "UNARCHIVE" : "ARCHIVE",
                reason: archiveReason.value.trim(),
                checklist: checked,
            });
            archiveOpen.value = false;
            notice.value = result;
            showSnackBar({ type: "success", message: t("Pending approval") });
            await load();
        } catch (caught) {
            archiveError.value = extractApiErrorMessage(caught);
        } finally {
            archiving.value = false;
        }
    };

    const removeCurrentRole = async () => {
        if (!role.value) return;
        const confirmed = await showConfirm({
            title: t("Delete unused access role"),
            message: `${role.value.name} (${role.value.slug})`,
            type: "error",
            requireText: role.value.slug,
        });
        if (!confirmed) return;
        saving.value = true;
        try {
            const result = await deleteRole(role.value.id);
            notice.value = result;
            showSnackBar({ type: "success", message: t("Pending approval") });
            await load();
        } catch (caught) {
            error.value = extractApiErrorMessage(caught);
        } finally {
            saving.value = false;
        }
    };

    const tabs = computed(() => {
        const userCount = role.value?.assignedUserCount ?? role.value?.assignedUsers.length ?? 0;
        const auditCount = role.value?.auditTrail.length ?? 0;
        return [
            { value: "authorities", label: t("Authorities & details") },
            { value: "users", label: `${t("Assigned users")} (${userCount})` },
            { value: "audit", label: `${t("Audit & approvals")} (${auditCount})` },
        ];
    });

    const usersTab = () => {
        const currentRole = role.value;
        if (!currentRole) return null;
        return (
            <SurfaceCard
                title={t("Assigned users")}
                subtitle={t("Staff accounts currently assigned to this role")}
                v-slots={{
                    headerActions: () => (
                        <PgButton
                            size="sm"
                            variant="tonal"
                            onClick={() => router.push({ name: "AdminUsers", query: { roleId: currentRole.id } })}
                        >
                            {t("View in Users")}
                        </PgButton>
                    ),
                }}
            >
                {currentRole.assignedUsers.length === 0 ? (
                    <EmptyState title={t("Assigned users")} description={t("No users are currently assigned to this role.")} />
                ) : (
                    <div class="pg-auth-diff__section">
                        <div class="pg-auth-diff__head">
                            <span>{t("Assigned users")}</span>
                            <span>{currentRole.assignedUsers.length}</span>
                        </div>
                        <div class="pg-auth-diff__body">
                            {currentRole.assignedUsers.map((user) => (
                                <div class="pg-auth-diff__row" key={user.id}>
                                    <div class="pg-auth-diff__title">
                                        <PgButton
                                            size="sm"
                                            variant="text"
                                            onClick={() => router.push({ name: "AdminUserDetail", params: { id: user.id } })}
                                        >
                                            {user.email}
                                        </PgButton>
                                    </div>
                                    <div style={{ display: "flex", gap: "6px", alignItems: "center" }}>
                                        <MetaPill size="x-small">{user.role}</MetaPill>
                                        <StatusBadge status={user.status} />
                                    </div>
                                </div>
                            ))}
                        </div>
                    </div>
                )}
            </SurfaceCard>
        );
    };

    const auditTab = () => {
        const currentRole = role.value;
        if (!currentRole) return null;
        return (
            <SurfaceCard title={t("Audit & approvals")} subtitle={t("Recorded governance changes for this role")}>
                {currentRole.auditTrail.length === 0 ? (
                    <EmptyState title={t("Audit & approvals")} description={t("No approval history yet")} />
                ) : (
                    <PgStack gap="sm">
                        {currentRole.auditTrail.map((entry) => (
                            <div class="pg-auth-diff__section" key={entry.id}>
                                <div class="pg-auth-diff__head">
                                    <span>{entry.action}</span>
                                    <span>{entry.createdAt}</span>
                                </div>
                                <div class="pg-auth-diff__body">
                                    <div class="pg-auth-diff__row">
                                        <span class="pg-auth-diff__title">{t("Actor")}</span>
                                        <code>{entry.actorId}</code>
                                    </div>
                                    {entry.after ? (
                                        <div class="pg-auth-diff__row">
                                            <span class="pg-auth-diff__title">{t("Changed")}</span>
                                            <JsonValueCell value={entry.after} />
                                        </div>
                                    ) : null}
                                </div>
                            </div>
                        ))}
                    </PgStack>
                )}
            </SurfaceCard>
        );
    };

    const body = () => {
        if (loading.value) return <div class="pg-auth-empty">{t("Loading...")}</div>;
        if (error.value && !catalog.value) return <PgAlert type="error">{error.value}</PgAlert>;
        const showFormTab = !editing.value || activeTab.value === "authorities";
        return (
            <PgStack gap="lg">
                <PageHeader
                    title={editing.value ? role.value?.name || t("Edit role") : t("Create role")}
                    subtitle={editing.value ? `${role.value?.slug || ""} · v${role.value?.version ?? 1}` : t("Role workspace")}
                    badge={editing.value && role.value ? (role.value.isSystem ? t("System") : t("Custom")) : t("Create role")}
                    badgeTone={role.value?.status === "ARCHIVED" ? "warning" : "info"}
                >
                    <PgButton variant="tonal" onClick={() => router.push({ name: "AdminRoles" })}>
                        {t("Roles")}
                    </PgButton>
                    {editing.value && role.value && canWrite.value ? (
                        <PgButton
                            variant="tonal"
                            prependIcon="mdi-content-copy"
                            onClick={() => router.push({ name: "AdminRoleCreate", query: { template: role.value!.id } })}
                        >
                            {t("Duplicate as template")}
                        </PgButton>
                    ) : null}
                    {editing.value && role.value && canWrite.value && !role.value.isSystem && !hasPendingApproval.value ? (
                        <PgButton
                            variant="tonal"
                            prependIcon={role.value.status === "ARCHIVED" ? "mdi-archive-arrow-up-outline" : "mdi-archive-arrow-down-outline"}
                            onClick={openArchiveModal}
                        >
                            {role.value.status === "ARCHIVED" ? t("Unarchive") : t("Archive")}
                        </PgButton>
                    ) : null}
                    {editing.value &&
                    role.value &&
                    canWrite.value &&
                    !role.value.isSystem &&
                    !hasPendingApproval.value &&
                    (role.value.assignedUserCount ?? role.value.assignedUsers.length) === 0 ? (
                        <PgButton variant="outlined-danger" prependIcon="mdi-delete-outline" onClick={removeCurrentRole}>
                            {t("Delete")}
                        </PgButton>
                    ) : null}
                </PageHeader>

                {hasPendingApproval.value && role.value?.pendingApprovalId ? (
                    <PgAlert type="warning">
                        <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                            <span>{t("This role has a pending approval request")}</span>
                            <PgButton
                                size="sm"
                                variant="tonal"
                                onClick={() => router.push({ name: "Approvals", query: { open: role.value!.pendingApprovalId! } })}
                            >
                                {t("Open approval")}
                            </PgButton>
                        </div>
                    </PgAlert>
                ) : null}

                {notice.value ? (
                    <PgAlert type="success">
                        <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                            <span>{t("Pending approval")}</span>
                            <PgButton
                                size="sm"
                                variant="tonal"
                                onClick={() => router.push({ name: "Approvals", query: { open: notice.value!.approvalRequestId } })}
                            >
                                {t("Open approval")}
                            </PgButton>
                        </div>
                    </PgAlert>
                ) : null}
                {error.value ? <PgAlert type="error">{error.value}</PgAlert> : null}

                {editing.value && role.value ? (
                    <PgSegmentedTabs
                        tabs={tabs.value}
                        modelValue={activeTab.value}
                        ariaLabel={t("Role workspace")}
                        onUpdate:modelValue={(value: string) => (activeTab.value = value as "authorities" | "users" | "audit")}
                    />
                ) : null}

                {editing.value && activeTab.value === "users" ? usersTab() : null}
                {editing.value && activeTab.value === "audit" ? auditTab() : null}

                {showFormTab ? (
                    <PgStack gap="lg">
                        <SurfaceCard title={t("Role profile")} subtitle={t("Default governance track")}>
                            <PgStack gap="md">
                                <div class="pg-auth-grid" style={{ gridTemplateColumns: "repeat(auto-fit, minmax(240px, 1fr))" }}>
                                    <FormField label={t("Role name")}>
                                        <PgTextField modelValue={name.value} onUpdate:modelValue={onName} disabled={formDisabled.value} />
                                    </FormField>
                                    <FormField label={t("Slug")}>
                                        <PgTextField
                                            modelValue={slug.value}
                                            onUpdate:modelValue={(value: string) => {
                                                slugTouched.value = true;
                                                slug.value = value;
                                            }}
                                            disabled={formDisabled.value || Boolean(editing.value && role.value?.isSystem)}
                                        />
                                    </FormField>
                                    <FormField label={t("Default governance track")}>
                                        <PgAutocomplete
                                            items={[...TRACKS]}
                                            clearable
                                            modelValue={track.value || null}
                                            onUpdate:modelValue={(value: string | null) => (track.value = value || "")}
                                            disabled={formDisabled.value}
                                        />
                                    </FormField>
                                </div>
                                <FormField label={t("Description")}>
                                    <PgTextField
                                        modelValue={description.value}
                                        onUpdate:modelValue={(value: string) => (description.value = value)}
                                        disabled={formDisabled.value}
                                    />
                                </FormField>
                                <div style={{ display: "flex", gap: "18px", flexWrap: "wrap" }}>
                                    <PgSwitch
                                        modelValue={isMaker.value}
                                        onUpdate:modelValue={(value: boolean) => (isMaker.value = value)}
                                        disabled={formDisabled.value}
                                        label={t("Default maker")}
                                        density="compact"
                                        hideDetails
                                    />
                                    <PgSwitch
                                        modelValue={isChecker.value}
                                        onUpdate:modelValue={(value: boolean) => (isChecker.value = value)}
                                        disabled={formDisabled.value}
                                        label={t("Default checker")}
                                        density="compact"
                                        hideDetails
                                    />
                                </div>
                                {!editing.value ? (
                                    <FormField label={t("Start from existing role")}>
                                        <PgAutocomplete
                                            items={templates.value.map((entry) => ({ title: `${entry.name} · ${entry.slug}`, value: entry.id }))}
                                            clearable
                                            modelValue={templateId.value}
                                            onUpdate:modelValue={(value: string | null) => applyTemplate(value)}
                                            disabled={formDisabled.value}
                                        />
                                    </FormField>
                                ) : null}
                                {editing.value && (role.value?.assignedUserCount ?? 0) > 0 ? (
                                    <PgAlert type="warning">
                                        {t("Affected users")}: {role.value?.assignedUserCount}. {t("Blast radius")}
                                    </PgAlert>
                                ) : null}
                            </PgStack>
                        </SurfaceCard>

                        <SurfaceCard title={t("Authorities")} subtitle={t("Least privilege reviewed")}>
                            <PgAuthorityMatrix
                                catalog={groups.value}
                                mode="role"
                                modelValue={authorities.value}
                                onUpdate:modelValue={(value: string[]) => (authorities.value = value || [])}
                                baseline={baseline.value}
                                grantableKeys={catalog.value?.grantableKeys}
                                sodWarnings={sodWarnings.value}
                                disabled={formDisabled.value}
                                readonly={!canWrite.value || hasPendingApproval.value}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Change review")} subtitle={t("Submit for approval")}>
                            <PgStack gap="md">
                                <PgAuthorityDiff
                                    catalog={groups.value}
                                    beforeAuthorities={baseline.value}
                                    afterAuthorities={authorities.value}
                                    governanceChanges={governanceChanges.value}
                                    affectedUserCount={role.value?.assignedUserCount || 0}
                                    sodWarnings={sodWarnings.value}
                                />
                                <FormField label={t("Reason")}>
                                    <PgTextField
                                        modelValue={reason.value}
                                        onUpdate:modelValue={(value: string) => (reason.value = value)}
                                        disabled={formDisabled.value}
                                    />
                                </FormField>
                                <FormChecklist
                                    checks={[...ROLE_CHECKS]}
                                    modelValue={checklist.value}
                                    onUpdate:modelValue={(value: Record<string, boolean>) => (checklist.value = value)}
                                    title={t("Change review")}
                                    complete={checklistComplete.value}
                                    show={!hasPendingApproval.value && canWrite.value}
                                />
                                <div style={{ display: "flex", justifyContent: "flex-end", gap: "8px" }}>
                                    <PgButton variant="tonal" onClick={() => router.push({ name: "AdminRoles" })} disabled={saving.value}>
                                        {t("Roles")}
                                    </PgButton>
                                    <PgButton variant="primary" onClick={submit} disabled={formDisabled.value}>
                                        {editing.value ? t("Submit for approval") : t("Create role")}
                                    </PgButton>
                                </div>
                            </PgStack>
                        </SurfaceCard>
                    </PgStack>
                ) : null}

                <FormModal
                    modelValue={archiveOpen.value}
                    onUpdate:modelValue={(open: boolean) => (archiveOpen.value = open)}
                    title={role.value?.status === "ARCHIVED" ? t("Unarchive") : t("Archive")}
                    subtitle={role.value ? `${role.value.name} (${role.value.slug})` : ""}
                    size="md"
                    loading={archiving.value}
                    submitLabel={t("Submit for approval")}
                    onSubmit={submitArchive}
                >
                    <PgStack gap="md">
                        {archiveError.value ? <PgAlert type="error">{archiveError.value}</PgAlert> : null}
                        <FormField label={role.value?.status === "ARCHIVED" ? t("Reason for unarchival") : t("Reason for archival")}>
                            <PgTextField
                                modelValue={archiveReason.value}
                                onUpdate:modelValue={(value: string) => (archiveReason.value = value)}
                                disabled={archiving.value}
                            />
                        </FormField>
                        <FormChecklist
                            checks={roleChecks.value}
                            modelValue={archiveChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (archiveChecklist.value = value)}
                            title={t("Change review")}
                            complete={ROLE_CHECKS.every((check) => archiveChecklist.value[check.key])}
                            show
                        />
                    </PgStack>
                </FormModal>
            </PgStack>
        );
    };

    return () => <ScreenContainer>{body()}</ScreenContainer>;
}, {
    props: {
        roleId: { type: String, default: null },
    },
    rerender: true,
});

export default RoleWorkspace;
