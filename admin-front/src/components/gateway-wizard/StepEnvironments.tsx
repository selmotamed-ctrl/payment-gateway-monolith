import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { areChecklistsVisible } from "@/constants/env";
import { PgAlert, PgButton, PgAutocomplete, PgProviderBadge, PgSwitch, PgTextField } from "@pg/ui";
import { SurfaceCard, SurfaceCardText } from "@pg/ui";
import { FormField } from "@pg/ui";
import { FormChecklist } from "@pg/ui";
import { StatusBadge } from "@pg/ui";
import { sandboxMode } from "@/state/sandbox";
import {
    credentialIsolationErrors,
    portalPlane,
    providerValidationMessageKey,
    validateAdminProviderClassification,
} from "@/utils/providerIdentity";
import {
    effectiveProviderClassOptions,
    loadProviderPolicy,
    providerPolicyOptions,
} from "@/state/providerPolicy";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { WizardSection } from "./WizardSection";
import type { WizardStepProps } from "./StepIdentity";
import { emptyEnvironment } from "./types";

const CREDENTIAL_CHECKLIST = [
    { key: "CREDENTIAL_REFS_VERIFIED", label: "Credential references verified" },
    { key: "ENVIRONMENT_MATCH_REVIEWED", label: "Environment match reviewed" },
    { key: "SECRET_STORAGE_VERIFIED", label: "Secret storage verified" },
    { key: "CREDENTIAL_CHECK_APPROVED", label: "Credential check approved" },
] as const;

const listToString = (list: string[]) => (list ?? []).join(", ");
const stringToList = (value: string) =>
    value
        .split(",")
        .map((entry) => entry.trim())
        .filter((entry) => !!entry);

const gridStyle = {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))",
    gap: "14px",
} as const;

type VerifyResult = { label: string; credentialSetId: string; status: "VERIFIED" | "FAILING"; message: string };

export const StepEnvironments = dc(
    (props: WizardStepProps) => {
        const { t } = useLocale();
        const showChecklists = areChecklistsVisible();
        const checking = ref(false);
        const credentialChecklist = ref<Record<string, boolean>>({});
        const checkResults = ref<VerifyResult[]>([]);
        const checkError = ref<string | null>(null);

        onMounted(() => {
            void loadProviderPolicy();
        });

        const plane = computed(() => portalPlane(sandboxMode.value) as "SANDBOX" | "LIVE");
        const planeEnv = computed<"SANDBOX" | "LIVE">(() => (plane.value === "SANDBOX" ? "SANDBOX" : "LIVE"));
        const policyOptions = computed(() => providerPolicyOptions.value);
        const providerClassItems = computed(() =>
            effectiveProviderClassOptions(plane.value).map((entry) => ({
                title: `${t(entry.sourceLabelKey)} · ${t(entry.environmentLabelKey)}`,
                value: `${entry.source}|${entry.environment}`,
            })),
        );
        const providerValue = computed(() => {
            const source = props.model.provider?.providerSource ?? "";
            const environment = props.model.provider?.providerEnvironment ?? "";
            return source && environment ? `${source}|${environment}` : "";
        });
        const providerErrors = computed(() =>
            validateAdminProviderClassification(
                {
                    providerSource: props.model.provider?.providerSource ?? "",
                    providerEnvironment: props.model.provider?.providerEnvironment ?? "",
                },
                plane.value,
                policyOptions.value,
            ),
        );
        const isolationErrors = computed(() => credentialIsolationErrors(props.model.credentialSets ?? []));
        const environments = computed(() => {
            const matching = (props.model.environments ?? []).filter((environment) => environment.env === planeEnv.value);
            return matching.length > 0 ? matching : [emptyEnvironment(planeEnv.value)];
        });
        const authFor = (env: "SANDBOX" | "LIVE") =>
            props.model.authByEnv?.[env] ?? (env === "LIVE" ? props.model.auth : undefined) ?? props.model.auth;

        const updateEnvironment = (index: number, patch: Partial<WizardStepProps["model"]["environments"][number]>) => {
            const existing = props.model.environments ?? [];
            const hasPlane = existing.some((environment) => environment.env === planeEnv.value);
            const base = hasPlane ? existing : [...existing, emptyEnvironment(planeEnv.value)];
            const environmentsNext = base.map((environment) => {
                if (environment.env !== planeEnv.value) return environment;
                const planeIndex = base.filter((entry) => entry.env === planeEnv.value).indexOf(environment);
                return planeIndex === index ? { ...environment, ...patch, env: planeEnv.value } : environment;
            });
            props.onChange({ ...props.model, environments: environmentsNext });
        };

        const updateAuth = (env: "SANDBOX" | "LIVE", patch: Record<string, unknown>) => {
            const current = authFor(env);
            const next = { ...current, ...patch };
            props.onChange({
                ...props.model,
                authByEnv: {
                    SANDBOX: props.model.authByEnv?.SANDBOX ?? props.model.auth,
                    LIVE: props.model.authByEnv?.LIVE ?? props.model.auth,
                    [env]: next,
                },
                auth: env === "LIVE" ? next : props.model.auth,
            });
        };

        const updateCredential = (index: number, patch: Partial<WizardStepProps["model"]["credentialSets"][number]>) => {
            const credentialSets = props.model.credentialSets.map((credential, credentialIndex) =>
                credentialIndex === index ? { ...credential, ...patch, env: planeEnv.value } : credential,
            );
            props.onChange({ ...props.model, credentialSets });
        };

        const addCredential = () => {
            props.onChange({
                ...props.model,
                credentialSets: [
                    ...props.model.credentialSets,
                    {
                        label: "",
                        ownerType: "PLATFORM",
                        settlementTarget: "PLATFORM_CLEARING",
                        env: planeEnv.value,
                        secret: "",
                        secretRef: "",
                    },
                ],
            });
        };

        const credentialChecklistComplete = computed(() => !showChecklists || CREDENTIAL_CHECKLIST.every((check) => credentialChecklist.value[check.key] === true));

        const runCredentialCheck = async () => {
            checking.value = true;
            checkResults.value = [];
            checkError.value = null;
            try {
                // The real verification endpoint verifies a persisted credential set. Persist the
                // current draft first (creating new sets) so the check never runs against stale
                // server state or reports success for an unsaved/empty set.
                if (!credentialChecklistComplete.value) {
                    checkError.value = t("Complete all credential check items before running the check");
                    return;
                }
                if (typeof props.onSave === "function") {
                    const saved = await props.onSave();
                    if (saved === false) {
                        checkError.value = t("Saving the draft failed. Fix the error above, then run the credential check again.");
                        return;
                    }
                }
                const configured = (props.model.credentialSets ?? []).filter((credential) => credential.id);
                if (configured.length === 0) {
                    checkError.value = t("Add and configure at least one credential set before running the check.");
                    return;
                }
                const results: VerifyResult[] = [];
                for (const credential of configured) {
                    const label = credential.label || credential.id || t("Credential set");
                    try {
                        await api.post(urlsMap.credentialSetVerify(credential.id!), {});
                        results.push({
                            label,
                            credentialSetId: credential.id!,
                            status: "VERIFIED",
                            message: t("Verified against the provider"),
                        });
                    } catch (error) {
                        results.push({
                            label,
                            credentialSetId: credential.id!,
                            status: "FAILING",
                            message: extractApiErrorMessage(error),
                        });
                    }
                }
                checkResults.value = results;
            } catch (error) {
                checkError.value = extractApiErrorMessage(error);
            } finally {
                checking.value = false;
            }
        };

        const allVerified = computed(
            () => checkResults.value.length > 0 && checkResults.value.every((result) => result.status === "VERIFIED"),
        );
        const failedResults = computed(() => checkResults.value.filter((result) => result.status !== "VERIFIED"));

        return () => (
            <SurfaceCard title={t("Environments & Auth")}>
                <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "18px" }}>
                    <div style={{ display: "flex", flexDirection: "row", gap: "10px", alignItems: "center", flexWrap: "wrap" }}>
                        <PgProviderBadge
                            providerSource={props.model.provider?.providerSource}
                            providerEnvironment={props.model.provider?.providerEnvironment}
                            executionPlane={plane.value}
                            showEnvironment={true}
                            showPlane={true}
                        />
                        {providerValue.value ? (
                            <FormField label={t("Provider class")}>
                                <PgAutocomplete
                                    items={providerClassItems.value}
                                    modelValue={providerValue.value}
                                    disabled={Boolean(props.model.id)}
                                    onUpdate:modelValue={(value: string) => {
                                        if (props.model.id) return;
                                        const [source, environment] = String(value ?? "").split("|");
                                        props.onChange({
                                            ...props.model,
                                            provider: {
                                                providerSource: (source ?? "") as any,
                                                providerEnvironment: (environment ?? "") as any,
                                            },
                                        });
                                    }}
                                />
                            </FormField>
                        ) : null}
                        {providerErrors.value.length > 0 && (
                            <PgAlert tone="danger" density="compact" messages={providerErrors.value.map((error) => t(providerValidationMessageKey(error)))} />
                        )}
                    </div>
                    <PgAlert tone="info" density="compact">
                        {t("This draft is scoped to the current execution plane. Only its environment and auth configuration are saved.")}
                    </PgAlert>
                    {props.model.id ? (
                        <PgAlert tone="info" density="compact">
                            {t("Provider classification is immutable after creation.")}
                        </PgAlert>
                    ) : null}
                    {isolationErrors.value.length > 0 && (
                        <PgAlert tone="danger" density="compact" messages={isolationErrors.value.map((error) => t(providerValidationMessageKey(error)))} />
                    )}
                    {environments.value.map((environment, index) => (
                        <WizardSection
                            key={environment.env}
                            title={`${environment.env} · ${t("Environment")}`}
                            divider={index > 0}
                            v-slots={{
                                actions: () => (
                                    <StatusBadge
                                        status={environment.enabled ? "ACTIVE" : "DISABLED"}
                                        label={environment.enabled ? t("Enabled") : t("Inactive")}
                                    />
                                ),
                            }}
                        >
                            <div style={gridStyle}>
                                <FormField label={t("Base URL")}>
                                    <PgTextField
                                        modelValue={environment.baseUrl}
                                        onUpdate:modelValue={(v: string) => updateEnvironment(index, { baseUrl: v })}
                                    />
                                </FormField>
                                <FormField label={t("Allowed Hosts")}>
                                    <PgTextField
                                        modelValue={listToString(environment.allowedHosts)}
                                        onUpdate:modelValue={(v: string) =>
                                            updateEnvironment(index, { allowedHosts: stringToList(v) })
                                        }
                                    />
                                </FormField>
                                <FormField label={t("Inbound IP Allowlist")}>
                                    <PgTextField
                                        modelValue={listToString(environment.inboundIpAllowlist)}
                                        onUpdate:modelValue={(v: string) =>
                                            updateEnvironment(index, { inboundIpAllowlist: stringToList(v) })
                                        }
                                    />
                                </FormField>
                                <FormField label={t("Enabled")}>
                                    <PgSwitch
                                        modelValue={environment.enabled}
                                        onUpdate:modelValue={(v: boolean | null) => updateEnvironment(index, { enabled: !!v })}
                                        density="compact"
                                        hideDetails
                                    />
                                </FormField>
                            </div>
                        </WizardSection>
                    ))}

                    {(() => {
                        const envKey = planeEnv.value;
                        const auth = authFor(envKey);
                        return (
                            <WizardSection
                                title={`${t("Auth Method")} · ${envKey}`}
                                v-slots={{
                                    actions: () => (
                                        <StatusBadge
                                            status={envKey}
                                            toneOverride={envKey === "LIVE" ? "danger" : "info"}
                                            showDot={false}
                                        />
                                    ),
                                }}
                            >
                                <div style={gridStyle}>
                                    <FormField label={t("Auth Method")}>
                                        <PgAutocomplete
                                            items={[
                                                "NONE",
                                                "API_KEY",
                                                "PERMANENT_TOKEN",
                                                "TOKEN_ENDPOINT",
                                                "REFRESH_TOKEN",
                                                "USERNAME_PASSWORD",
                                                "BASIC",
                                                "REQUEST_SIGNATURE",
                                                "OAUTH2_CLIENT_CREDENTIALS",
                                                "MUTUAL_TLS",
                                            ]}
                                            modelValue={auth.method}
                                            onUpdate:modelValue={(v: any) => updateAuth(envKey, { method: v })}
                                        />
                                    </FormField>
                                    <FormField label={t("Auth Apply")}>
                                        <PgAutocomplete
                                            items={["HEADER", "QUERY", "BODY"]}
                                            modelValue={auth.authApply ?? "HEADER"}
                                            onUpdate:modelValue={(v: any) => updateAuth(envKey, { authApply: v })}
                                        />
                                    </FormField>
                                    <FormField label={t("Header name")}>
                                        <PgTextField
                                            modelValue={auth.headerName ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { headerName: v })}
                                        />
                                    </FormField>
                                    {auth.authApply === "QUERY" && (
                                        <FormField label={t("Query name")}>
                                            <PgTextField
                                                modelValue={auth.queryName ?? ""}
                                                onUpdate:modelValue={(v: string) => updateAuth(envKey, { queryName: v })}
                                            />
                                        </FormField>
                                    )}
                                    {auth.authApply === "BODY" && (
                                        <FormField label={t("Body name")}>
                                            <PgTextField
                                                modelValue={auth.bodyName ?? ""}
                                                onUpdate:modelValue={(v: string) => updateAuth(envKey, { bodyName: v })}
                                            />
                                        </FormField>
                                    )}
                                    <FormField label="username">
                                        <PgTextField
                                            modelValue={auth.username}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { username: v })}
                                        />
                                    </FormField>
                                    <FormField label="key_ref" sensitiveMakerChecker>
                                        <PgTextField
                                            modelValue={auth.keyRef}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { keyRef: v })}
                                        />
                                    </FormField>
                                    <FormField label="token_url">
                                        <PgTextField
                                            modelValue={auth.tokenUrl}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { tokenUrl: v })}
                                        />
                                    </FormField>
                                    <FormField label="token_endpoint">
                                        <PgTextField
                                            modelValue={auth.tokenEndpoint ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { tokenEndpoint: v })}
                                        />
                                    </FormField>
                                    <FormField label="refresh_url">
                                        <PgTextField
                                            modelValue={auth.refreshUrl ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { refreshUrl: v })}
                                        />
                                    </FormField>
                                    <FormField label="client_id">
                                        <PgTextField
                                            modelValue={auth.clientId ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { clientId: v })}
                                        />
                                    </FormField>
                                    <FormField label="client_secret" sensitiveMakerChecker>
                                        <PgTextField
                                            type="password"
                                            modelValue={auth.clientSecret ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { clientSecret: v })}
                                        />
                                    </FormField>
                                    <FormField label="client_id_ref">
                                        <PgTextField
                                            modelValue={auth.clientIdRef}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { clientIdRef: v })}
                                        />
                                    </FormField>
                                    <FormField label="client_secret_ref" sensitiveMakerChecker>
                                        <PgTextField
                                            modelValue={auth.clientSecretRef}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { clientSecretRef: v })}
                                        />
                                    </FormField>
                                    <FormField label="signature_header">
                                        <PgTextField
                                            modelValue={auth.signatureHeader ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { signatureHeader: v })}
                                        />
                                    </FormField>
                                    <FormField label="timestamp_header">
                                        <PgTextField
                                            modelValue={auth.timestampHeader ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { timestampHeader: v })}
                                        />
                                    </FormField>
                                    <FormField label="signature_algorithm">
                                        <PgTextField
                                            modelValue={auth.signatureAlgorithm ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { signatureAlgorithm: v })}
                                        />
                                    </FormField>
                                    <FormField label="scope">
                                        <PgTextField
                                            modelValue={auth.scope ?? ""}
                                            onUpdate:modelValue={(v: string) => updateAuth(envKey, { scope: v })}
                                        />
                                    </FormField>
                                </div>
                            </WizardSection>
                        );
                    })()}

                    <WizardSection
                        title={t("Write Only")}
                        divider
                        v-slots={{
                            actions: () => (
                                <PgButton variant="tonal" size="small" onClick={addCredential}>
                                    {t("Add")}
                                </PgButton>
                            ),
                        }}
                    >
                        {props.model.credentialSets.map((credential, index) => (
                            <WizardSection
                                key={index}
                                title={credential.label || `${t("Write Only")} ${index + 1}`}
                                divider={index > 0}
                                v-slots={{
                                    actions: () => (
                                        <StatusBadge
                                            status={credential.env}
                                            toneOverride={credential.env === "LIVE" ? "warning" : "info"}
                                        />
                                    ),
                                }}
                            >
                                <div style={gridStyle}>
                                    <FormField label={t("Token Name")}>
                                        <PgTextField
                                            modelValue={credential.label}
                                            onUpdate:modelValue={(v: string) => updateCredential(index, { label: v })}
                                        />
                                    </FormField>
                                    <FormField label={t("Owner")}>
                                        <PgAutocomplete
                                            items={["PLATFORM", "MERCHANT"]}
                                            modelValue={credential.ownerType}
                                            onUpdate:modelValue={(v: any) => updateCredential(index, { ownerType: v })}
                                        />
                                    </FormField>
                                    {credential.ownerType === "MERCHANT" && (
                                        <FormField label={t("Owning merchant")} required>
                                            <PgTextField
                                                modelValue={credential.ownerMerchantId ?? ""}
                                                onUpdate:modelValue={(v: string) => updateCredential(index, { ownerMerchantId: v })}
                                            />
                                        </FormField>
                                    )}
                                    <FormField label={t("Settlement Target")}>
                                        <PgAutocomplete
                                            items={["PLATFORM_CLEARING", "MERCHANT_DIRECT", "PROVIDER_HELD"]}
                                            modelValue={credential.settlementTarget}
                                            onUpdate:modelValue={(v: any) => updateCredential(index, { settlementTarget: v })}
                                        />
                                    </FormField>
                                    <FormField label={t("Environment")}>
                                        <PgAutocomplete
                                            items={[planeEnv.value]}
                                            modelValue={planeEnv.value}
                                            onUpdate:modelValue={() => undefined}
                                        />
                                    </FormField>
                                    <FormField label={t("Secret")} sensitiveMakerChecker>
                                        <PgTextField
                                            type="password"
                                            modelValue={credential.secret}
                                            onUpdate:modelValue={(v: string) => updateCredential(index, { secret: v })}
                                        />
                                    </FormField>
                                    <FormField label="secret_ref" sensitiveMakerChecker>
                                        <PgTextField
                                            modelValue={credential.secretRef}
                                            onUpdate:modelValue={(v: string) => updateCredential(index, { secretRef: v })}
                                        />
                                    </FormField>
                                </div>
                            </WizardSection>
                        ))}

                        <FormChecklist
                            checks={CREDENTIAL_CHECKLIST.map((check) => ({ key: check.key, label: check.label }))}
                            modelValue={credentialChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (credentialChecklist.value = value)}
                            show={showChecklists}
                            title={t("Credential check checklist")}
                            incompleteMessage={t("Complete all credential check items before running the check")}
                            complete={credentialChecklistComplete.value}
                        />

                        <PgAlert tone="info" density="compact">
                            {t("Credential Check saves the draft and runs the real credential verification endpoint for each configured credential set. The Simulator step is an offline flow simulator and never proves credentials.")}
                        </PgAlert>

                        <div style={{ display: "flex", flexDirection: "row", gap: "12px", alignItems: "center", flexWrap: "wrap" }}>
                            <PgButton color="primary" loading={checking.value} disabled={!credentialChecklistComplete.value} onClick={() => void runCredentialCheck()}>
                                {t("Credential Check")}
                            </PgButton>
                        </div>
                        {checkError.value && (
                            <PgAlert tone="danger" density="compact">
                                {checkError.value}
                            </PgAlert>
                        )}
                        {checkResults.value.length > 0 && (
                            <PgAlert tone={allVerified.value ? "success" : "danger"} density="compact">
                                <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                                    {checkResults.value.map((result) => (
                                        <div key={result.credentialSetId} style={{ display: "flex", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                                            <StatusBadge
                                                status={result.status}
                                                label={t(result.status)}
                                                toneOverride={result.status === "VERIFIED" ? "success" : "danger"}
                                            />
                                            <strong>{result.label}</strong>
                                            <span>{result.message}</span>
                                        </div>
                                    ))}
                                    {failedResults.value.length > 0 && (
                                        <span>{t("Credential Check failed for at least one credential set. The gateway cannot use a failing credential set.")}</span>
                                    )}
                                </div>
                            </PgAlert>
                        )}
                    </WizardSection>
                </SurfaceCardText>
            </SurfaceCard>
        );
    },
    {
        props: ["model", "onChange", "onSave", "saving", "error"],
    },
);

export default StepEnvironments;
