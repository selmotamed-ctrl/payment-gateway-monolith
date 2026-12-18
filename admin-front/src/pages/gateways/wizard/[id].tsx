import { dc } from "@/utils/dc";
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { onBeforeRouteLeave, useRoute, useRouter } from "vue-router";
import {PgAlert, PgButton, PgStack} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {SurfaceCard} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {StateView} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showConfirm } from "@/utils/confirm";
import { showSnackBar } from "@/utils/snackBar";
import {
    buildCredentialSetCreatePayload,
    buildGatewayAuthPayload,
    buildRouteCreatePayload,
    credentialIsolationErrors,
    defaultProviderClassForPlane,
    providerValidationMessageKey,
    routeEnvironmentForClassification,
    routeEnvironmentForPlane,
    portalPlane,
    validateAdminProviderClassification,
    type AdminWizardAuth,
} from "@/utils/providerIdentity";
import { loadProviderPolicy, providerPolicy, providerPolicyOptions } from "@/state/providerPolicy";
import { sandboxMode } from "@/state/sandbox";
import { defaultAuth, emptyDraft, emptyEnvironment, type WizardDraft } from "@/components/gateway-wizard/types";
import { StepBar } from "@/components/gateway-wizard/StepBar";
import { StepIdentity } from "@/components/gateway-wizard/StepIdentity";
import { StepEnvironments } from "@/components/gateway-wizard/StepEnvironments";
import { StepCustomerCatalog } from "@/components/gateway-wizard/StepCustomerCatalog";
import { StepCryptoProfile } from "@/components/gateway-wizard/StepCryptoProfile";
import { StepFlowBuilder } from "@/components/gateway-wizard/StepFlowBuilder";
import { StepClientAction } from "@/components/gateway-wizard/StepClientAction";
import { StepStatusRules } from "@/components/gateway-wizard/StepStatusRules";
import { StepSimulator } from "@/components/gateway-wizard/StepSimulator";

import {MetaPill} from "@pg/ui";
const STEPS = [
    { key: "identity", title: "Identity & Basics" },
    { key: "environments", title: "Environments & Auth" },
    { key: "catalog", title: "Customer Catalog" },
    { key: "crypto", title: "Crypto Profiles" },
    { key: "flows", title: "Flow Builder" },
    { key: "channels", title: "Client Action & Channels" },
    { key: "status", title: "Status Rules & Costs" },
    { key: "simulator", title: "Simulator & Approval" },
];

const mergeDraft = (base: WizardDraft, payload: any, activeEnv: "SANDBOX" | "LIVE" = "LIVE"): WizardDraft => {
    const next: WizardDraft = { ...base };
    const source = payload?.draft ?? payload?.version ?? payload ?? {};
    if (source.identity) {
        next.identity = { ...base.identity, ...source.identity };
    }
    if (Array.isArray(source.environments) && source.environments.length > 0) {
        next.environments = source.environments;
    }
    if (source.auth) {
        next.auth = { ...base.auth, ...source.auth };
    }
    const authMapSource = source.authByEnv ?? source.auth_by_env ?? source.authByEnvironment ?? source.auth_by_environment;
    if (authMapSource && typeof authMapSource === "object") {
        next.authByEnv = {
            SANDBOX: { ...(next.authByEnv?.SANDBOX ?? defaultAuth()), ...(authMapSource.SANDBOX ?? authMapSource.sandbox ?? {}) },
            LIVE: { ...(next.authByEnv?.LIVE ?? defaultAuth()), ...(authMapSource.LIVE ?? authMapSource.live ?? {}) },
        };
    } else if (source.auth && typeof source.auth === "object") {
        const authEnv = String((source.auth as Record<string, unknown>).env ?? "").toUpperCase();
        const targetEnv = authEnv === "LIVE" || authEnv === "SANDBOX" ? authEnv : activeEnv;
        next.authByEnv = {
            SANDBOX: { ...(base.authByEnv?.SANDBOX ?? defaultAuth()), ...(next.authByEnv?.SANDBOX ?? {}) },
            LIVE: { ...(base.authByEnv?.LIVE ?? defaultAuth()), ...(next.authByEnv?.LIVE ?? {}) },
            [targetEnv]: { ...(base.authByEnv?.[targetEnv] ?? defaultAuth()), ...(next.authByEnv?.[targetEnv] ?? {}), ...source.auth },
        };
    }
    if (source.provider && typeof source.provider === "object") {
        next.provider = {
            providerSource: (source.provider.providerSource ?? source.provider.provider_source ?? base.provider.providerSource ?? "") as WizardDraft["provider"]["providerSource"],
            providerEnvironment: (source.provider.providerEnvironment ?? source.provider.provider_environment ?? base.provider.providerEnvironment ?? "") as WizardDraft["provider"]["providerEnvironment"],
        };
    } else if (source.providerSource || source.provider_source || source.providerEnvironment || source.provider_environment) {
        next.provider = {
            providerSource: (source.providerSource ?? source.provider_source ?? "") as WizardDraft["provider"]["providerSource"],
            providerEnvironment: (source.providerEnvironment ?? source.provider_environment ?? "") as WizardDraft["provider"]["providerEnvironment"],
        };
    }
    if (Array.isArray(source.credentialSets) && source.credentialSets.length > 0) {
        next.credentialSets = source.credentialSets;
    }
    if (Array.isArray(source.rails) && source.rails.length > 0) {
        next.rails = source.rails;
    }
    if (Array.isArray(source.cryptoProfiles) && source.cryptoProfiles.length > 0) {
        next.cryptoProfiles = source.cryptoProfiles;
    }
    if (Array.isArray(source.flows) && source.flows.length > 0) {
        next.flows = source.flows;
    }
    if (Array.isArray(source.clientActions) && source.clientActions.length > 0) {
        next.clientActions = source.clientActions;
    }
    if (Array.isArray(source.confirmationChannels) && source.confirmationChannels.length > 0) {
        next.confirmationChannels = source.confirmationChannels;
    }
    if (Array.isArray(source.pollPolicies) && source.pollPolicies.length > 0) {
        next.pollPolicies = source.pollPolicies;
    }
    if (Array.isArray(source.statusRules) && source.statusRules.length > 0) {
        next.statusRules = source.statusRules;
    }
    if (Array.isArray(source.errorMaps) && source.errorMaps.length > 0) {
        next.errorMaps = source.errorMaps;
    }
    if (source.amountPipeline) {
        next.amountPipeline = { ...base.amountPipeline, ...source.amountPipeline };
    }
    if (source.costModel) {
        next.costModel = { ...base.costModel, ...source.costModel };
    }
    if (source.statementMapping) {
        next.statementMapping = { ...base.statementMapping, ...source.statementMapping };
    }
    if (source.rollbackVersionId !== undefined) {
        next.rollbackVersionId = source.rollbackVersionId;
    }
    return next;
};

const GatewayWizardPage = dc(() => {
    const { t } = useLocale();
    const route = useRoute();
    const router = useRouter();

    const activeEnv = (): "SANDBOX" | "LIVE" => (sandboxMode.value ? "SANDBOX" : "LIVE");
    const draft = ref<WizardDraft>(emptyDraft(activeEnv()));
    const step = ref(1);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const saving = ref(false);
    const saveError = ref<string | null>(null);
    const dirty = ref(false);
    const gatewayCode = ref("");
    const gatewayName = ref("");
    const versionNumber = ref<number | null>(null);
    const versionState = ref("");

    const gatewayId = computed(() => String(route.params.id ?? ""));
    const versionId = ref("");

    const warnBeforeUnload = (event: BeforeUnloadEvent) => {
        if (!dirty.value) return;
        event.preventDefault();
        event.returnValue = "";
    };

    onMounted(() => window.addEventListener("beforeunload", warnBeforeUnload));
    onUnmounted(() => window.removeEventListener("beforeunload", warnBeforeUnload));

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            await loadProviderPolicy();
            const gatewayResponse = await api.get(urlsMap.gatewayDetail(gatewayId.value));
            const gatewayPayload = gatewayResponse.data?.data ?? gatewayResponse.data ?? {};
            const gateway = gatewayPayload.gateway ?? gatewayPayload;
            gatewayCode.value = String(gateway.code ?? "");
            gatewayName.value = String(gateway.name ?? "");
            const versions: any[] = Array.isArray(gateway.versions) ? gateway.versions : [];
            const newestFirst = [...versions].sort(
                (left, right) => (right.versionNumber ?? 0) - (left.versionNumber ?? 0),
            );
            let version = newestFirst.find((entry) => entry.state === "DRAFT");

            if (!version?.id && versions.length > 0) {
                throw new Error("This gateway has no draft version. Open the gateway details and use Clone to draft first.");
            }

            if (!version?.id) {
                const created = await api.post(urlsMap.gatewayVersions(gatewayId.value), {
                    version: 1,
                    changelog: "Initial wizard draft",
                });
                const createdPayload = created.data?.data ?? created.data ?? {};
                version = {
                    id: createdPayload.id ?? createdPayload.versionId,
                    versionNumber: createdPayload.versionNumber,
                };
            }
            if (!version?.id) {
                throw new Error("The gateway version could not be resolved");
            }
            versionId.value = String(version.id);
            versionNumber.value = typeof version.versionNumber === "number" ? version.versionNumber : null;
            versionState.value = String(version.state ?? "");

            const response = await api.get(urlsMap.gatewayVersionDetail(versionId.value));
            const payload = response.data?.data ?? response.data ?? {};
            const envKey = activeEnv();
            const plane = portalPlane(sandboxMode.value);
            const merged = mergeDraft(emptyDraft(envKey), payload, envKey);
            merged.versionId = payload?.versionId ?? payload?.id ?? versionId.value;
            merged.id = gateway.id ?? gatewayId.value;
            // Filter server projections to the current execution plane. The core only returns
            // rows of its own plane, but legacy/dirty data or a mirrored read may include both.
            const planeEnvironments = (merged.environments ?? []).filter(
                (environment) => String(environment.env).toUpperCase() === envKey,
            );
            merged.environments = planeEnvironments.length > 0 ? planeEnvironments : [emptyEnvironment(envKey)];
            merged.credentialSets = (merged.credentialSets ?? []).filter(
                (credential) => String(credential.env).toUpperCase() === envKey || !credential.env,
            );
            merged.authByEnv = {
                SANDBOX: { ...(merged.authByEnv?.SANDBOX ?? defaultAuth()) },
                LIVE: { ...(merged.authByEnv?.LIVE ?? defaultAuth()) },
                [envKey]: { ...defaultAuth(), ...(merged.authByEnv?.[envKey] ?? {}) },
            } as WizardDraft["authByEnv"];
            merged.auth = merged.authByEnv[envKey];
            if (gateway.code) {
                merged.identity = {
                    ...merged.identity,
                    code: gateway.code,
                    name: gateway.name ?? merged.identity.name,
                    operator: gateway.operator ?? merged.identity.operator,
                    country: gateway.country ?? merged.identity.country,
                    aliases: gateway.aliases ?? merged.identity.aliases,
                    kind: gateway.kind ?? merged.identity.kind,
                    verificationState: gateway.verificationState ?? merged.identity.verificationState,
                    riskClass: gateway.riskClass ?? merged.identity.riskClass,
                };
                if (gateway.providerSource || gateway.provider_source || gateway.providerEnvironment || gateway.provider_environment) {
                    merged.provider = {
                        providerSource: (gateway.providerSource ?? gateway.provider_source ?? "") as WizardDraft["provider"]["providerSource"],
                        providerEnvironment: (gateway.providerEnvironment ?? gateway.provider_environment ?? "") as WizardDraft["provider"]["providerEnvironment"],
                    };
                } else if (merged.provider.providerSource || merged.provider.providerEnvironment) {
                    merged.provider = { ...merged.provider };
                }
                if (!merged.provider.providerSource && !merged.provider.providerEnvironment) {
                    merged.provider = defaultProviderClassForPlane(plane) as WizardDraft["provider"];
                }
            }
            draft.value = merged;
            dirty.value = false;
        } catch (e) {
            error.value = extractApiErrorMessage(e);
        } finally {
            loading.value = false;
        }
    };

    void load();

    watch(gatewayId, () => {
        void load();
    });

    const amountOrUndefined = (value: string) => {
        const trimmed = (value ?? "").trim();
        return trimmed.length > 0 ? trimmed : undefined;
    };

    const saveStep = async (stepNumber: number) => {
        const vid = draft.value.versionId ?? versionId.value;
        const gid = draft.value.id ?? gatewayId.value;
        const plane = portalPlane(sandboxMode.value);
        const envKey: "SANDBOX" | "LIVE" = sandboxMode.value ? "SANDBOX" : "LIVE";
        const classification = {
            providerSource: draft.value.provider?.providerSource ?? "",
            providerEnvironment: draft.value.provider?.providerEnvironment ?? "",
        };
        const authFor = (env: "SANDBOX" | "LIVE") =>
            draft.value.authByEnv?.[env] ?? (env === "LIVE" ? draft.value.auth : defaultAuth());
        saving.value = true;
        saveError.value = null;
        try {
            if (stepNumber === 1) {
                if (classification.providerSource || classification.providerEnvironment) {
                    const providerErrors = validateAdminProviderClassification(
                        classification as any,
                        plane,
                        providerPolicyOptions.value,
                    );
                    if (providerErrors.length > 0) {
                        throw new Error(t(providerValidationMessageKey(providerErrors[0]!)));
                    }
                }
                await api.patch(urlsMap.gatewayDetail(gid), {
                    code: draft.value.identity.code,
                    name: draft.value.identity.name,
                    operator: draft.value.identity.operator,
                    country: draft.value.identity.country,
                    kind: draft.value.identity.kind,
                    aliases: draft.value.identity.aliases,
                    riskClass: draft.value.identity.riskClass,
                    evidenceLevel: draft.value.identity.verificationState === "VERIFIED" ? "VERIFIED" : "PARTIAL",
                    ...(classification.providerSource ? { providerSource: classification.providerSource } : {}),
                    ...(classification.providerEnvironment ? { providerEnvironment: classification.providerEnvironment } : {}),
                });
            } else if (stepNumber === 2) {
                const isolationErrors = credentialIsolationErrors(draft.value.credentialSets ?? []);
                if (isolationErrors.length > 0) {
                    throw new Error(t(providerValidationMessageKey(isolationErrors[0]!)));
                }
                if (!classification.providerSource || !classification.providerEnvironment) {
                    throw new Error(t(providerValidationMessageKey("PROVIDER_SOURCE_REQUIRED")));
                }
                const providerErrors = validateAdminProviderClassification(
                    classification as any,
                    plane,
                    providerPolicyOptions.value,
                );
                if (providerErrors.length > 0) {
                    throw new Error(t(providerValidationMessageKey(providerErrors[0]!)));
                }
                const environment =
                    draft.value.environments.find((entry) => entry.env === envKey) ?? emptyEnvironment(envKey);
                await api.put(urlsMap.gatewayVersionEnvironments(vid), {
                    environments: [
                        {
                            code: environment.env,
                            env: envKey,
                            baseUrl: environment.baseUrl,
                            allowedHosts: environment.allowedHosts,
                            inboundIpAllowlist: environment.inboundIpAllowlist,
                            active: environment.enabled,
                            enabled: environment.enabled,
                        },
                    ],
                    env: envKey,
                });
                const auth = authFor(envKey) as AdminWizardAuth;
                await api.put(urlsMap.gatewayVersionAuth(vid), buildGatewayAuthPayload(envKey, auth));
                for (const credential of draft.value.credentialSets) {
                    if (String(credential.env).toUpperCase() !== envKey) {
                        throw new Error(t(providerValidationMessageKey("ROUTE_ENVIRONMENT_MISMATCH")));
                    }
                    const secret = credential.secret || credential.secretRef;
                    if (!secret) continue;
                    const entries = [
                        {
                            key: credential.label || "secret",
                            type: "HEADER" as const,
                            value: secret,
                            isSecret: true,
                        },
                    ];
                    if (credential.id) {
                        await api.put(urlsMap.credentialSetDetail(credential.id), { entries });
                    } else {
                        const payload = buildCredentialSetCreatePayload(
                            {
                                gatewayCode: draft.value.identity.code,
                                env: envKey,
                                ownerType: credential.ownerType,
                                ownerMerchantId: credential.ownerMerchantId,
                                externalMerchantId: credential.label || "PLATFORM",
                                settlementTarget: credential.settlementTarget,
                                providerSource: classification.providerSource,
                                providerEnvironment: classification.providerEnvironment,
                            },
                            entries,
                        );
                        const response = await api.post(urlsMap.credentialSetsList, payload);
                        const created = response.data?.data ?? response.data ?? {};
                        if (created.id) credential.id = created.id;
                    }
                }
            } else if (stepNumber === 3) {
                for (const rail of draft.value.rails) {
                    const code = rail.code?.trim().toLowerCase();
                    if (!code) continue;
                    const capabilities: Record<string, boolean> = {};
                    for (const capability of rail.capabilities ?? []) capabilities[capability] = true;
                    let railId = rail.id;
                    if (railId) {
                        await api.patch(urlsMap.railDetail(railId), {
                            nameAr: rail.nameAr || rail.nameEn || code,
                            nameEn: rail.nameEn || rail.nameAr || code,
                            minAmount: amountOrUndefined(rail.minAmount) ?? "0",
                            maxAmount: amountOrUndefined(rail.maxAmount),
                            capabilities,
                            active: true,
                        });
                    } else {
                        const response = await api.post(urlsMap.railsList, {
                            code,
                            nameAr: rail.nameAr || rail.nameEn || code,
                            nameEn: rail.nameEn || rail.nameAr || code,
                            collectionMode: rail.collectionMode,
                            currency: (rail.currency || "LYD").toUpperCase(),
                            minAmount: amountOrUndefined(rail.minAmount) ?? "0",
                            maxAmount: amountOrUndefined(rail.maxAmount),
                            capabilities,
                        });
                        railId = response.data?.data?.id ?? response.data?.id;
                        if (railId) rail.id = railId;
                    }
                    if (railId && rail.fields.length > 0) {
                        await api.put(urlsMap.railFields(railId), {
                            fields: rail.fields.map((field, index) => ({
                                code: field.fieldKey || `field_${index + 1}`,
                                labelAr: field.labelAr || field.labelEn || field.fieldKey || `field_${index + 1}`,
                                labelEn: field.labelEn || field.labelAr || field.fieldKey || `field_${index + 1}`,
                                type: field.inputType,
                                required: field.required,
                                regex: field.regex || undefined,
                                minLength: field.minLength ?? undefined,
                                maxLength: field.maxLength ?? undefined,
                                sensitivity: field.sensitivity,
                                normalizer: field.normalizer,
                                options: field.options,
                                order: index,
                            })),
                        });
                    }
                    if (railId && !rail.routeId) {
                        const routePayload =
                            classification.providerSource && classification.providerEnvironment
                                ? buildRouteCreatePayload(
                                      {
                                          railId,
                                          gatewayId: gid,
                                          environment: routeEnvironmentForClassification(classification as any, plane),
                                          providerSource: classification.providerSource,
                                          providerEnvironment: classification.providerEnvironment,
                                          priority: 0,
                                          credentialPolicy: "PLATFORM",
                                      },
                                      plane,
                                      providerPolicyOptions.value,
                                  )
                                : {
                                      railId,
                                      gatewayId: gid,
                                      environment: routeEnvironmentForPlane(plane),
                                      priority: 0,
                                      credentialPolicy: "PLATFORM",
                                  };
                        const routeResponse = await api.post(urlsMap.routesList, routePayload);
                        const route = routeResponse.data?.data ?? routeResponse.data ?? {};
                        if (route.id) rail.routeId = route.id;
                    }
                }
            } else if (stepNumber === 4) {
                if (draft.value.cryptoProfiles.length > 0) {
                    await api.put(urlsMap.gatewayVersionCryptoProfiles(vid), {
                        cryptoProfiles: draft.value.cryptoProfiles,
                    });
                }
            } else if (stepNumber === 5) {
                await api.put(urlsMap.gatewayVersionFlows(vid), { flows: draft.value.flows });
            } else if (stepNumber === 6) {
                if (draft.value.confirmationChannels.length > 0 || draft.value.pollPolicies.length > 0) {
                    await api.put(urlsMap.gatewayVersionChannels(vid), {
                        clientActions: draft.value.clientActions,
                        confirmationChannels: draft.value.confirmationChannels,
                        pollPolicies: draft.value.pollPolicies,
                    });
                }
            } else if (stepNumber === 7) {
                if (draft.value.statusRules.length > 0) {
                    await api.put(urlsMap.gatewayVersionStatusRules(vid), {
                        statusRules: draft.value.statusRules,
                    });
                }
                if (draft.value.errorMaps.length > 0) {
                    await api.put(urlsMap.gatewayVersionErrorMaps(vid), { errorMaps: draft.value.errorMaps });
                }
                await api.put(urlsMap.gatewayVersionSettings(vid), {
                    amountPipeline: draft.value.amountPipeline,
                });
                const routeId = draft.value.rails.find((rail) => rail.routeId)?.routeId;
                if (routeId) {
                    await api.patch(urlsMap.routeDetail(routeId), {
                        costModel: {
                            model: draft.value.costModel.model,
                            flatFee: draft.value.costModel.flatFee,
                            percentFee: draft.value.costModel.percentFee,
                            minFee: draft.value.costModel.minFee,
                            maxFee: draft.value.costModel.maxFee,
                            currency: draft.value.costModel.currency,
                        },
                    });
                }
            }
            dirty.value = false;
            showSnackBar({ type: "success", message: t("Saved") });
            return true;
        } catch (e) {
            saveError.value = e instanceof Error && !(e as any).isAxiosError ? t(e.message) : extractApiErrorMessage(e);
            showSnackBar({ type: "error", message: saveError.value });
            return false;
        } finally {
            saving.value = false;
        }
    };

    onBeforeRouteLeave(async () => {
        if (!dirty.value) return true;
        return showConfirm({
            title: t("Discard unsaved wizard changes?"),
            message: t("This gateway version has changes that were not saved. Leaving now discards them."),
            submitButtonLabel: t("Discard changes"),
            type: "warning",
            onConfirm: async () => undefined,
        });
    });

    const onChange = (next: WizardDraft) => {
        draft.value = next;
        dirty.value = true;
    };

    const goToStep = async (target: number) => {
        if (target === step.value) return;
        if (dirty.value && !(await saveStep(step.value))) return;
        step.value = target;
    };

    const goNext = async () => {
        if (step.value < STEPS.length) await goToStep(step.value + 1);
    };

    const goBack = async () => {
        if (step.value > 1) await goToStep(step.value - 1);
    };

    const stepProps = () => ({
        model: draft.value,
        onChange,
        onSave: () => saveStep(step.value),
        saving: saving.value,
        error: saveError.value,
    });

    const renderStep = () => {
        switch (step.value) {
            case 1:
                return <StepIdentity {...stepProps()} />;
            case 2:
                return <StepEnvironments {...stepProps()} />;
            case 3:
                return <StepCustomerCatalog {...stepProps()} />;
            case 4:
                return <StepCryptoProfile {...stepProps()} />;
            case 5:
                return <StepFlowBuilder {...stepProps()} />;
            case 6:
                return <StepClientAction {...stepProps()} />;
            case 7:
                return <StepStatusRules {...stepProps()} />;
            case 8:
                return <StepSimulator {...stepProps()} />;
            default:
                return null;
        }
    };

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Gateway Wizard")} subtitle={t("Eight steps from identity to a governed live release.")}>
                        <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap", justifyContent: "flex-end" }}>
                            {gatewayCode.value && <MonoRef value={gatewayCode.value} />}
                            {versionNumber.value !== null && (
                                <StatusBadge
                                    status={versionState.value || "DRAFT"}
                                    label={`v${versionNumber.value} · ${versionState.value || t("Draft")}`}
                                />
                            )}
                            <MetaPill color={dirty.value ? "warning" : "primary"} variant="tonal" size="small">
                                {dirty.value ? t("Unsaved changes") : `${t("Step")} ${step.value} ${t("of Steps")} ${STEPS.length}`}
                            </MetaPill>
                        </ThemedView>
                </PageHeader>

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : loading.value ? (
                    <StateView loading={true} />
                ) : (
                    <>
                        {versionState.value === "LIVE" && (
                            <PgAlert tone="warning">
                                {t("You are editing the version that is currently LIVE. Review each change carefully before saving.")}
                            </PgAlert>
                        )}
                        <SurfaceCard noPadding>
                            <StepBar
                                modelValue={step.value}
                                steps={STEPS.map((item) => ({ key: item.key, label: t(item.title) }))}
                                ariaLabel={t("Step")}
                                onSelect={(value: number) => void goToStep(value)}
                            />
                        </SurfaceCard>

                        {renderStep()}

                        {saveError.value && (
                            <PgAlert tone="danger" density="compact">
                                {saveError.value}
                            </PgAlert>
                        )}

                        <ThemedView style={{ flexDirection: "row", justifyContent: "space-between", gap: "12px" }}>
                            <PgButton variant="tonal" disabled={step.value <= 1 || saving.value} onClick={() => void goBack()}>
                                {t("Back")}
                            </PgButton>
                            <ThemedView style={{ flexDirection: "row", gap: "10px" }}>
                                <PgButton
                                    variant="text"
                                    loading={saving.value}
                                    onClick={async () => {
                                        const ok = await saveStep(step.value);
                                        if (ok) {
                                            showSnackBar({ type: "success", message: t("Saved") });
                                        }
                                    }}
                                >
                                    {t("Save")}
                                </PgButton>
                                {step.value < STEPS.length && (
                                    <PgButton color="primary" loading={saving.value} onClick={() => void goNext()}>
                                        {t("Continue")}
                                    </PgButton>
                                )}
                                {step.value === STEPS.length && (
                                    <PgButton variant="text" onClick={() => void router.push({ name: "Gateways" })}>
                                        {t("Close")}
                                    </PgButton>
                                )}
                            </ThemedView>
                        </ThemedView>
                    </>
                )}
            </PgStack>
        </ScreenContainer>
    );
});

export default GatewayWizardPage;
