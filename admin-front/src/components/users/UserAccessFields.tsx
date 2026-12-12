import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {
    PgAlert,
    PgAutocomplete,
    PgAuthorityMatrix,
    PgAuthorityDiff,
    PgButton,
    PgSwitch,
    FormChecklist,
    FormField,
    SectionFields,
} from "@pg/ui";
import { ADMIN_ROLES } from "@/utils/authorities";
import { authorityCatalog, loadRoles, type AuthorityCatalog, type Role } from "@/api/roles";
import { localizeAuthorityCatalog } from "@/constants/i18n/roles";
import {
    USER_EDIT_CHECKS,
    USER_STATUSES,
    authorityKeys,
    type UserAccessCapabilities,
    type UserAccessDraft,
    type UserAccessSource,
} from "./userAccess";

type UserAccessFieldsProps = {
    modelValue: UserAccessDraft;
    source?: UserAccessSource | null;
    capabilities: UserAccessCapabilities;
    checklist: Record<string, boolean>;
    showChecklists: boolean;
    checklistComplete: boolean;
    incompleteMessage: string;
};

const sodFor = (keys: string[], rules: AuthorityCatalog["sodRules"]) => {
    const has = (key: string) => keys.includes(key);
    const any = (list: string[]) => list.some(has);
    const warnings: any[] = [];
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

/**
 * The governed access form shared by the users table's inspect drawer and the full profile page.
 * It only renders the security controls the viewer may manage; the server enforces the same
 * boundaries on every write.
 */
export const UserAccessFields = dc(
    (props: UserAccessFieldsProps, _expose, { emit }) => {
        const { t, current } = useLocale();
        const catalog = ref<AuthorityCatalog | null>(null);
        const roles = ref<Role[]>([]);
        const loading = ref(true);
        const loadError = ref("");

        onMounted(async () => {
            try {
                const [catalogData, roleList] = await Promise.all([authorityCatalog(), loadRoles()]);
                catalog.value = catalogData;
                roles.value = roleList;
            } catch (error) {
                loadError.value = error instanceof Error ? error.message : String(error);
            } finally {
                loading.value = false;
            }
        });

        const update = (patch: Partial<UserAccessDraft>) =>
            emit?.("update:modelValue", { ...props.modelValue, ...patch });
        const updateChecklist = (value: Record<string, boolean>) =>
            emit?.("update:checklist", value);
        const canAssign = computed(() => Boolean(props.capabilities.manageAccess || props.capabilities.assignRoles));
        const canManageProfile = computed(() => Boolean(props.capabilities.manageAccess));

        const selectedRoles = computed(() =>
            roles.value.filter(
                (role) => role.status !== "ARCHIVED" && (props.modelValue.roleIds || []).includes(role.id),
            ),
        );
        const assignableRoles = computed(() => roles.value.filter((role) => role.status !== "ARCHIVED"));
        const inherited = computed<Record<string, { roleId: string; roleName: string }[]>>(() => {
            const map: Record<string, { roleId: string; roleName: string }[]> = {};
            for (const role of selectedRoles.value) {
                for (const key of role.authorityKeys || []) {
                    map[key] = [...(map[key] || []), { roleId: role.id, roleName: role.name }];
                }
            }
            return map;
        });
        const inheritedKeys = computed(() => Object.keys(inherited.value));
        const effective = computed(() => {
            const keys = new Set<string>();
            for (const key of inheritedKeys.value) {
                if (!(props.modelValue.deniedAuthorities || []).includes(key)) keys.add(key);
            }
            for (const key of props.modelValue.directAuthorities || []) {
                if (!(props.modelValue.deniedAuthorities || []).includes(key)) keys.add(key);
            }
            return Array.from(keys).sort();
        });
        const baselineEffective = computed(() => {
            if (props.source?.effectiveAuthorities?.length) return props.source.effectiveAuthorities;
            if (props.source?.authoritiesMap) return authorityKeys(props.source.authoritiesMap);
            return effective.value;
        });
        const baselineDenied = computed(() => props.source?.deniedAuthorities || []);
        const baselineRoles = computed(() =>
            (props.source?.assignedRoles || []).map((role) => ({ id: role.id, slug: role.slug, name: role.name })),
        );
        const draftRoles = computed(() =>
            selectedRoles.value.map((role) => ({ id: role.id, slug: role.slug, name: role.name })),
        );
        const groups = computed(() =>
            catalog.value
                ? localizeAuthorityCatalog(catalog.value.groups, current.value, t, catalog.value.authorities)
                : [],
        );
        const sodWarnings = computed(() => sodFor(effective.value, catalog.value?.sodRules || []));
        const governanceChanges = computed(() => {
            const draft = props.modelValue;
            const changes: Record<string, unknown> = {};
            const baseRole = draft.baselineRole ?? props.source?.role;
            const baseStatus = draft.baselineStatus ?? props.source?.status;
            const baseMaker = draft.baselineIsMaker ?? props.source?.isMaker;
            const baseChecker = draft.baselineIsChecker ?? props.source?.isChecker;
            const baseMfa = draft.baselineMfaRequired ?? props.source?.mfaRequired;
            if (baseRole === undefined || baseRole !== draft.role) changes.governanceTrack = draft.role;
            if (baseStatus === undefined || baseStatus !== draft.status) changes.status = draft.status;
            if (baseMaker === undefined || baseMaker !== draft.isMaker) changes.isMaker = draft.isMaker;
            if (baseChecker === undefined || baseChecker !== draft.isChecker) changes.isChecker = draft.isChecker;
            if (baseMfa === undefined || baseMfa !== draft.mfaRequired) changes.mfaRequired = draft.mfaRequired;
            return changes;
        });
        const hasDirectOverrides = computed(
            () => (props.modelValue.directAuthorities?.length ?? 0) > 0 || (props.modelValue.deniedAuthorities?.length ?? 0) > 0,
        );

        const roleItems = computed(() =>
            assignableRoles.value.map((role) => ({
                title: `${role.name}${role.authorityCount ? ` · ${role.authorityCount}` : ""}`,
                value: role.id,
                subtitle: role.slug,
            })),
        );

        return () => (
            <>
                <SectionFields title={t("Roles and access")}>
                    <FormField
                        label={t("Assigned roles")}
                        hint={t("Composable access roles. A user may hold several; direct overrides refine the result.")}
                        sensitiveMakerChecker
                    >
                        <PgAutocomplete
                            multiple
                            items={roleItems.value}
                            modelValue={props.modelValue.roleIds}
                            onUpdate:modelValue={(value: string[]) => update({ roleIds: value || [] })}
                            disabled={!canAssign.value || loading.value}
                        />
                    </FormField>
                    <FormField
                        label={t("Governance track")}
                        hint={t("Determines domain checker eligibility (FINANCE, MLRO, COMPLIANCE, SECURITY_ADMIN, …) and AML confidentiality.")}
                        sensitiveMakerChecker
                    >
                        <PgAutocomplete
                            items={[...ADMIN_ROLES] as string[]}
                            modelValue={props.modelValue.role}
                            onUpdate:modelValue={(value: string | null) => update({ role: value ?? "OPERATOR" })}
                            disabled={!canManageProfile.value}
                        />
                    </FormField>
                    <FormField label={t("Status")} sensitiveMakerChecker>
                        <PgAutocomplete
                            items={[...USER_STATUSES] as string[]}
                            modelValue={props.modelValue.status}
                            onUpdate:modelValue={(value: string | null) => update({ status: value ?? "ACTIVE" })}
                            disabled={!canManageProfile.value}
                        />
                    </FormField>
                </SectionFields>

                {loadError.value ? <PgAlert type="error">{loadError.value}</PgAlert> : null}

                <FormField
                    label={t("Direct authority overrides")}
                    hint={t("Inherited permissions come from the assigned roles. Direct grants add; deny overrides subtract without cloning a whole role.")}
                    sensitiveMakerChecker
                    fullWidth
                >
                    <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                        {hasDirectOverrides.value && canAssign.value ? (
                            <div style={{ display: "flex", justifyContent: "flex-end" }}>
                                <PgButton
                                    size="sm"
                                    variant="tonal"
                                    prependIcon="mdi-restore"
                                    disabled={!canAssign.value || loading.value}
                                    onClick={() => update({ directAuthorities: [], deniedAuthorities: [] })}
                                >
                                    {t("Reset direct overrides")}
                                </PgButton>
                            </div>
                        ) : null}
                        <PgAuthorityMatrix
                            catalog={groups.value}
                            mode="user"
                            modelValue={props.modelValue.directAuthorities || []}
                            denied={props.modelValue.deniedAuthorities || []}
                            inherited={inherited.value}
                            baseline={baselineEffective.value}
                            baselineDenied={baselineDenied.value}
                            grantableKeys={catalog.value?.grantableKeys}
                            sodWarnings={sodWarnings.value}
                            disabled={!canAssign.value || loading.value}
                            density="compact"
                            onUpdate:modelValue={(value: string[]) => update({ directAuthorities: value || [] })}
                            onUpdate:denied={(value: string[]) => update({ deniedAuthorities: value || [] })}
                        />
                    </div>
                </FormField>

                <PgAuthorityDiff
                    catalog={groups.value}
                    beforeAuthorities={props.modelValue.baselineAuthorities || baselineEffective.value}
                    afterAuthorities={effective.value}
                    beforeDenied={props.modelValue.baselineDeniedAuthorities || baselineDenied.value}
                    afterDenied={props.modelValue.deniedAuthorities || []}
                    rolesBefore={baselineRoles.value}
                    rolesAfter={draftRoles.value}
                    governanceChanges={governanceChanges.value}
                    sodWarnings={sodWarnings.value}
                    title={t("Change review")}
                />

                {props.capabilities.manageSecurity && (
                    <SectionFields title={t("Security controls")}>
                        <FormField
                            label={t("Require MFA")}
                            hint={t("Disabling MFA is a loosening change and needs a different checker. Enabling it applies immediately.")}
                        >
                            <PgSwitch
                                color="primary"
                                density="compact"
                                hideDetails
                                modelValue={props.modelValue.mfaRequired}
                                onUpdate:modelValue={(value: boolean | null) => update({ mfaRequired: value === true })}
                            />
                        </FormField>
                        <FormField
                            label={t("Maker")}
                            hint={t("Maker and checker flags define who may propose and approve sensitive changes.")}
                            sensitiveMakerChecker
                        >
                            <PgSwitch
                                color="primary"
                                density="compact"
                                hideDetails
                                modelValue={props.modelValue.isMaker}
                                onUpdate:modelValue={(value: boolean | null) => update({ isMaker: value === true })}
                            />
                        </FormField>
                        <FormField label={t("Checker")} sensitiveMakerChecker>
                            <PgSwitch
                                color="primary"
                                density="compact"
                                hideDetails
                                modelValue={props.modelValue.isChecker}
                                onUpdate:modelValue={(value: boolean | null) => update({ isChecker: value === true })}
                            />
                        </FormField>
                    </SectionFields>
                )}

                <FormChecklist
                    checks={[...USER_EDIT_CHECKS]}
                    modelValue={props.checklist}
                    onUpdate:modelValue={updateChecklist}
                    show={props.showChecklists}
                    title={t("Access change checklist")}
                    complete={props.checklistComplete}
                    incompleteMessage={props.incompleteMessage}
                />
            </>
        );
    },
    {
        props: {
            modelValue: { type: Object, required: true },
            source: { type: Object, default: null },
            capabilities: { type: Object, required: true },
            checklist: { type: Object, default: () => ({}) },
            showChecklists: { type: Boolean, default: true },
            checklistComplete: { type: Boolean, default: true },
            incompleteMessage: { type: String, default: "" },
        },
        emits: ["update:modelValue", "update:checklist"],
        rerender: true,
    },
);

export default UserAccessFields;
