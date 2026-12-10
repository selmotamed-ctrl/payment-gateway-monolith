import { computed, onMounted, ref, watch } from "vue";
import { dc } from "@/utils/dc";
import { useRouter } from "vue-router";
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
    PgAuthorityMatrix,
    PgAuthorityDiff,
    PgSegmentedTabs,
    StatusBadge,
    MetaPill,
    EmptyState,
} from "@pg/ui";
import { authorityCatalog, createRole, fetchRole, loadRoles, patchRole, type AuthorityCatalog, type Role, type RoleDetail, type SodWarning } from "@/api/roles";
import { localizeAuthorityCatalog } from "@/constants/i18n/roles";
import { showSnackBar } from "@/utils/snackBar";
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

    const name = ref("");
    const slug = ref("");
    const slugTouched = ref(false);
    const description = ref("");
    const track = ref<string>(editing.value ? "" : "");
    const isMaker = ref(false);
    const isChecker = ref(false);
    const authorities = ref<string[]>([]);
    const baseline = ref<string[]>([]);
    const reason = ref("");
    const checklist = ref<Record<string, boolean>>({});
    const activeTab = ref("details");

    const tabs = computed(() =>
        editing.value
            ? [
                  { value: "details", label: t("Authorities") },
                  { value: "users", label: t("Assigned users"), count: role.value?.assignedUserCount ?? role.value?.assignedUsers?.length ?? 0 },
                  { value: "audit", label: t("Audit & approvals"), count: role.value?.auditTrail?.length ?? 0 },
              ]
            : [],
    );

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
                const first = templates.value.find((entry) => !entry.isSystem) || templates.value[0];
                templateId.value = null;
                if (first) {
                    /* the template loader stays empty until chosen */
                }
            }
        } catch (caught) {
            error.value = extractApiErrorMessage(caught);
        } finally {
            loading.value = false;
        }
    };

    onMounted(load);
    watch(
        () => props.roleId,
        () => {
            activeTab.value = "details";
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
                if (!name.value) name.value = `Copy of ${detail.name}`;
            })
            .catch((caught) => {
                showSnackBar({ type: "error", message: extractApiErrorMessage(caught) });
            });
    };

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
        if (!name.value.trim()) {
            error.value = t("Role name");
            return;
        }
        if (!checklistComplete.value) {
            error.value = "Complete the checklist";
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
                showSnackBar({ type: "success", message: t("Pending approval") });
            } else if (role.value) {
                if (!role.value.isSystem && slug.value && slug.value !== role.value.slug) {
                    payload.slug = slug.value;
                }
                payload.baseVersion = role.value.version;
                const result = await patchRole(role.value.id, payload);
                notice.value = result;
                showSnackBar({ type: "success", message: t("Pending approval") });
                await load();
            }
        } catch (caught) {
            error.value = extractApiErrorMessage(caught);
        } finally {
            saving.value = false;
        }
    };

    const body = () => {
        if (loading.value) return <div class="pg-auth-empty">{t("Read-only")}…</div>;
        if (error.value && !catalog.value) return <PgAlert type="error">{error.value}</PgAlert>;
        return (
            <PgStack gap="lg">
                <PageHeader
                    title={editing.value ? t("Edit role") : t("Create role")}
                    subtitle={editing.value ? role.value?.slug || "" : t("Role workspace")}
                    badge={editing.value && role.value ? (role.value.isSystem ? t("System") : t("Custom")) : t("Create role")}
                    badgeTone="info"
                >
                    <PgButton variant="tonal" onClick={() => router.push({ name: "AdminRoles" })}>
                        {t("Roles")}
                    </PgButton>
                </PageHeader>

                {notice.value ? (
                    <PgAlert type="success">
                        <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                            <span>{t("Pending approval")}</span>
                            <PgButton size="sm" variant="tonal" onClick={() => router.push({ name: "Approvals" })}>
                                {t("Open approval")}
                            </PgButton>
                        </div>
                    </PgAlert>
                ) : null}
                {error.value ? <PgAlert type="error">{error.value}</PgAlert> : null}
                {role.value?.pendingApprovalId ? (
                    <PgAlert type="info">
                        {t("Pending approval")}
                        {" · "}
                        <PgButton size="sm" variant="text" onClick={() => router.push({ name: "Approvals" })}>
                            {t("Open approval")}
                        </PgButton>
                    </PgAlert>
                ) : null}

                {editing.value ? (
                    <PgSegmentedTabs
                        modelValue={activeTab.value}
                        tabs={tabs.value}
                        onUpdate:modelValue={(value: string) => (activeTab.value = value)}
                        ariaLabel={t("Role workspace")}
                    />
                ) : null}

                {!editing.value || activeTab.value === "details" ? (
                    <>
                <SurfaceCard title={t("Role profile")} subtitle={t("Default governance track")}>
                    <PgStack gap="md">
                        <div class="pg-auth-grid" style={{ gridTemplateColumns: "repeat(auto-fit, minmax(240px, 1fr))" }}>
                            <FormField label={t("Role name")}>
                                <PgTextField modelValue={name.value} onUpdate:modelValue={onName} disabled={saving.value} />
                            </FormField>
                            <FormField label={t("Slug")}>
                                <PgTextField
                                    modelValue={slug.value}
                                    onUpdate:modelValue={(value: string) => {
                                        slugTouched.value = true;
                                        slug.value = value;
                                    }}
                                    disabled={saving.value || Boolean(editing.value && role.value?.isSystem)}
                                />
                            </FormField>
                            <FormField label={t("Default governance track")}>
                                <PgAutocomplete
                                    items={[...TRACKS]}
                                    modelValue={track.value || null}
                                    onUpdate:modelValue={(value: string | null) => (track.value = value || "")}
                                    disabled={saving.value}
                                />
                            </FormField>
                        </div>
                        <FormField label={t("Description")}>
                            <PgTextField
                                modelValue={description.value}
                                onUpdate:modelValue={(value: string) => (description.value = value)}
                                disabled={saving.value}
                            />
                        </FormField>
                        <div style={{ display: "flex", gap: "18px", flexWrap: "wrap" }}>
                            <label style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                <PgSwitch modelValue={isMaker.value} onUpdate:modelValue={(value: boolean) => (isMaker.value = value)} density="compact" hideDetails />
                                {t("Default maker")}
                            </label>
                            <label style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                                <PgSwitch modelValue={isChecker.value} onUpdate:modelValue={(value: boolean) => (isChecker.value = value)} density="compact" hideDetails />
                                {t("Default checker")}
                            </label>
                        </div>
                        {!editing.value ? (
                            <FormField label={t("Start from existing role")}>
                                <PgAutocomplete
                                    items={templates.value.map((entry) => ({ title: `${entry.name} · ${entry.slug}`, value: entry.id }))}
                                    modelValue={templateId.value}
                                    onUpdate:modelValue={(value: string | null) => applyTemplate(value)}
                                    disabled={saving.value}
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
                        disabled={saving.value || !canWrite.value}
                        readonly={!canWrite.value}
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
                                disabled={saving.value}
                            />
                        </FormField>
                        <FormChecklist
                            checks={roleChecks.value}
                            modelValue={checklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (checklist.value = value)}
                            title={t("Change review")}
                            complete={checklistComplete.value}
                            show
                        />
                        <div style={{ display: "flex", justifyContent: "flex-end", gap: "8px" }}>
                            <PgButton variant="tonal" onClick={() => router.push({ name: "AdminRoles" })} disabled={saving.value}>
                                {t("Roles")}
                            </PgButton>
                            <PgButton variant="primary" onClick={submit} disabled={saving.value || !canWrite.value || Boolean(notice.value) || Boolean(role.value?.pendingApprovalId)}>
                                {editing.value ? t("Submit for approval") : t("Create role")}
                            </PgButton>
                        </div>
                    </PgStack>
                </SurfaceCard>
                    </>
                ) : activeTab.value === "users" ? (
                    <SurfaceCard title={t("Assigned users")} subtitle={t("Blast radius")}>
                        {role.value && role.value.assignedUsers.length > 0 ? (
                            <PgStack gap="sm">
                                {role.value.assignedUsers.map((user) => (
                                    <div
                                        key={user.id}
                                        style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap", padding: "6px 0", borderBottom: "1px solid var(--pg-border-subtle)" }}
                                    >
                                        <PgButton size="sm" variant="text" onClick={() => router.push({ name: "AdminUserDetail", params: { id: user.id } })}>
                                            {user.email}
                                        </PgButton>
                                        <MetaPill size="x-small">{user.role}</MetaPill>
                                        <StatusBadge status={user.status} />
                                    </div>
                                ))}
                                {(role.value.assignedUserCount ?? 0) > role.value.assignedUsers.length ? (
                                    <div class="pg-auth-empty">
                                        {t("Affected users")}: {role.value.assignedUserCount}
                                    </div>
                                ) : null}
                            </PgStack>
                        ) : (
                            <EmptyState title={t("No records yet")} />
                        )}
                    </SurfaceCard>
                ) : (
                    <SurfaceCard title={t("Audit & approvals")} subtitle={t("Four-eyes")}>
                        {role.value && role.value.auditTrail.length > 0 ? (
                            <PgStack gap="sm">
                                {role.value.auditTrail.map((entry) => (
                                    <div
                                        key={entry.id}
                                        style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap", padding: "6px 0", borderBottom: "1px solid var(--pg-border-subtle)" }}
                                    >
                                        <MetaPill size="x-small">{entry.action}</MetaPill>
                                        <span style={{ fontSize: "12px" }}>{entry.actorId}</span>
                                        <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>{entry.createdAt}</span>
                                        <PgButton size="sm" variant="text" onClick={() => router.push({ name: "Approvals" })}>
                                            {t("Open approval")}
                                        </PgButton>
                                    </div>
                                ))}
                            </PgStack>
                        ) : (
                            <EmptyState title={t("No records yet")} />
                        )}
                    </SurfaceCard>
                )}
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
