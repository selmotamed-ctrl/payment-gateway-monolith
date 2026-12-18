/**
 * Pure provider-identity helpers for the admin portal forms.
 *
 * The backend owns classification validation; these helpers keep the browser
 * payloads and the pre-submit messages consistent and testable. Nothing infers a
 * provider source or environment from a name, URL or legacy env flag.
 */
import {
    parseProviderEnvironment,
    parseProviderSource,
    providerClassOptions,
    validateProviderClass,
    type ExecutionPlane,
    type ProviderIdentityInput,
    type ProviderSource,
    type ProviderEnvironment,
} from "../../../packages/ui/src/lib/providerIdentity";

export type AdminProviderClassification = {
    providerSource: ProviderSource | "";
    providerEnvironment: ProviderEnvironment | "";
};

export type ProviderValidationError =
    | "PROVIDER_SOURCE_REQUIRED"
    | "PROVIDER_ENVIRONMENT_REQUIRED"
    | "PROVIDER_CLASS_ILLEGAL_PAIR"
    | "PROVIDER_CLASS_FORBIDDEN_ON_PLANE"
    | "ROUTE_ENVIRONMENT_MISMATCH"
    | "SECRET_REUSED_ACROSS_ENVIRONMENTS"
    | "MERCHANT_OWNER_REQUIRED";

export const providerValidationMessageKey = (error: string): string => {
    switch (error) {
        case "PROVIDER_SOURCE_REQUIRED":
            return "Choose a provider source";
        case "PROVIDER_ENVIRONMENT_REQUIRED":
            return "Choose a provider environment";
        case "PROVIDER_CLASS_ILLEGAL_PAIR":
            return "This provider source and environment combination is not allowed";
        case "PROVIDER_CLASS_FORBIDDEN_ON_PLANE":
            return "This provider class is not allowed on the current execution plane";
        case "ROUTE_ENVIRONMENT_MISMATCH":
            return "The route environment does not match the provider environment";
        case "SECRET_REUSED_ACROSS_ENVIRONMENTS":
            return "A credential secret cannot be reused across provider environments";
        case "MERCHANT_OWNER_REQUIRED":
            return "Choose the owning merchant for a merchant credential set";
        default:
            return "Check the provider classification";
    }
};

export const portalPlane = (isSandbox: boolean): ExecutionPlane => (isSandbox ? "SANDBOX" : "LIVE");

export const providerClassSelectOptions = (
    plane: ExecutionPlane,
    options: { testingServer?: boolean; allowOfficialSandboxOnLive?: boolean } = {},
) =>
    providerClassOptions(plane, options).map((entry) => ({
        title: `${entry.sourceLabelKey} · ${entry.environmentLabelKey}`,
        value: `${entry.source}|${entry.environment}`,
        source: entry.source,
        environment: entry.environment,
        badgeKey: entry.badgeKey,
    }));

export const parseProviderClassValue = (value: unknown): AdminProviderClassification => {
    const raw = String(value ?? "");
    const [sourceRaw, environmentRaw] = raw.split("|");
    const source = parseProviderSource(sourceRaw);
    const environment = parseProviderEnvironment(environmentRaw);
    return {
        providerSource: source === "UNKNOWN" ? "" : source,
        providerEnvironment: environment === "UNKNOWN" ? "" : environment,
    };
};

export const formatProviderClassValue = (classification: { providerSource?: string; providerEnvironment?: string }): string => {
    const source = parseProviderSource(classification.providerSource);
    const environment = parseProviderEnvironment(classification.providerEnvironment);
    if (source === "UNKNOWN" || environment === "UNKNOWN") return "";
    return `${source}|${environment}`;
};

export const defaultProviderClassForPlane = (plane: ExecutionPlane): AdminProviderClassification => {
    if (plane === "SANDBOX") {
        // Matches the backend/DB default for a Sandbox integration: emulated Fake Rails provider.
        return { providerSource: "EMULATED_FAKE_RAILS", providerEnvironment: "EMULATOR" };
    }
    return { providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "PRODUCTION" };
};

export const validateAdminProviderClassification = (
    classification: AdminProviderClassification,
    plane: ExecutionPlane,
    options: { testingServer?: boolean; allowOfficialSandboxOnLive?: boolean } = {},
): ProviderValidationError[] =>
    validateProviderClass(classification.providerSource, classification.providerEnvironment, plane, options) as ProviderValidationError[];

export const providerClassificationPayload = (classification: AdminProviderClassification): Record<string, string> => {
    const payload: Record<string, string> = {};
    const source = parseProviderSource(classification.providerSource);
    const environment = parseProviderEnvironment(classification.providerEnvironment);
    if (source !== "UNKNOWN") payload.providerSource = source;
    if (environment !== "UNKNOWN") payload.providerEnvironment = environment;
    return payload;
};

export const providerIdentityInputFrom = (row: Record<string, unknown> | null | undefined): ProviderIdentityInput | null => {
    if (!row) return null;
    const nested = (row.providerIdentity ?? row.provider_identity ?? row.provider ?? null) as ProviderIdentityInput | null;
    if (nested && typeof nested === "object") return nested;
    const source = row.providerSource ?? row.provider_source;
    const environment = row.providerEnvironment ?? row.provider_environment;
    const plane = row.executionPlane ?? row.execution_plane;
    if (!source && !environment && !plane) return null;
    return {
        family: (row.family ?? row.providerFamily ?? row.name ?? row.code) as string | undefined,
        providerSource: source as string | undefined,
        providerEnvironment: environment as string | undefined,
        executionPlane: plane as string | undefined,
        provenance: row.provenance as string | undefined,
        provenanceDetail: row.provenanceDetail as string | undefined,
        credentialState: row.credentialState as string | undefined,
        readiness: row.readiness as string | undefined,
    };
};

export const gatewayProviderIdentity = (gateway: Record<string, unknown>): ProviderIdentityInput => ({
    family: String(gateway.name ?? gateway.code ?? ""),
    ...(providerIdentityInputFrom(gateway) ?? {}),
});

export const initialGatewayCreateForm = (plane: ExecutionPlane) => {
    const classification = defaultProviderClassForPlane(plane);
    return {
        code: "",
        name: "",
        operator: "",
        kind: "DIRECT",
        country: "LY",
        riskClass: "NORMAL",
        ...classification,
    };
};

export const buildGatewayCreatePayload = (
    form: {
        code: string;
        name: string;
        operator: string;
        kind: string;
        country: string;
        riskClass: string;
        providerSource?: string;
        providerEnvironment?: string;
    },
    plane: ExecutionPlane,
    options: { testingServer?: boolean; allowOfficialSandboxOnLive?: boolean } = {},
): Record<string, unknown> => {
    const errors = validateAdminProviderClassification(
        {
            providerSource: parseProviderSource(form.providerSource),
            providerEnvironment: parseProviderEnvironment(form.providerEnvironment),
        },
        plane,
        options,
    );
    if (errors.length > 0) {
        throw new Error(providerValidationMessageKey(errors[0]!));
    }
    return {
        code: form.code.trim().toLowerCase(),
        name: form.name.trim(),
        operator: form.operator.trim() || form.name.trim(),
        kind: form.kind,
        country: form.country.trim().toUpperCase() || "LY",
        riskClass: form.riskClass,
        ...providerClassificationPayload({
            providerSource: parseProviderSource(form.providerSource),
            providerEnvironment: parseProviderEnvironment(form.providerEnvironment),
        }),
    };
};

export type AdminWizardAuth = {
    method: string;
    authApply?: "HEADER" | "QUERY" | "BODY";
    username: string;
    keyRef: string;
    tokenUrl: string;
    clientIdRef: string;
    clientSecretRef: string;
    extraHeaders: Array<{ key: string; value: string }>;
    headerName?: string;
    queryName?: string;
    bodyName?: string;
    tokenEndpoint?: string;
    refreshUrl?: string;
    refreshPeriodMs?: number | null;
    signatureHeader?: string;
    timestampHeader?: string;
    signatureAlgorithm?: string;
    clientId?: string;
    clientSecret?: string;
    scope?: string;
};

export const buildGatewayAuthPayload = (
    env: "SANDBOX" | "LIVE",
    auth: AdminWizardAuth,
    _classification?: AdminProviderClassification,
): Record<string, unknown> => {
    // Provider classification lives on the gateway integration, never on the per-environment
    // auth document (the core auth schema is strict and rejects provider keys).
    const settings: Record<string, unknown> = {
        username: auth.username,
        keyRef: auth.keyRef,
        tokenUrl: auth.tokenUrl || auth.tokenEndpoint || auth.refreshUrl || "",
        clientIdRef: auth.clientIdRef,
        clientSecretRef: auth.clientSecretRef,
        extraHeaders: auth.extraHeaders ?? [],
    };
    const optional: Array<[string, unknown]> = [
        ["headerName", auth.headerName],
        ["queryName", auth.queryName],
        ["bodyName", auth.bodyName],
        ["tokenEndpoint", auth.tokenEndpoint],
        ["refreshUrl", auth.refreshUrl],
        ["refreshPeriodMs", auth.refreshPeriodMs],
        ["signatureHeader", auth.signatureHeader],
        ["timestampHeader", auth.timestampHeader],
        ["signatureAlgorithm", auth.signatureAlgorithm],
        ["clientId", auth.clientId],
        ["clientSecret", auth.clientSecret],
        ["scope", auth.scope],
    ];
    for (const [key, value] of optional) {
        if (value !== undefined && value !== null && value !== "") {
            settings[key] = value;
        }
    }
    const tokenSource = String(auth.tokenUrl || auth.tokenEndpoint || auth.refreshUrl || "").trim();
    if (tokenSource) {
        if (!settings.tokenEndpoint && (auth.method === "TOKEN_ENDPOINT" || auth.method === "OAUTH2_CLIENT_CREDENTIALS" || auth.method === "REFRESH_TOKEN")) {
            settings.tokenEndpoint = tokenSource;
        }
        if (!settings.refreshUrl && (auth.method === "REFRESH_TOKEN" || auth.method === "OAUTH2_CLIENT_CREDENTIALS")) {
            settings.refreshUrl = tokenSource;
        }
    }
    return {
        env,
        authMethod: auth.method,
        authApply: auth.authApply || "HEADER",
        settings,
    };
};

export const credentialIsolationErrors = (
    credentials: ReadonlyArray<{ env: string; secret?: string; secretRef?: string }>,
): ProviderValidationError[] => {
    const live = credentials.filter((entry) => String(entry.env).toUpperCase() === "LIVE");
    const sandbox = credentials.filter((entry) => String(entry.env).toUpperCase() === "SANDBOX");
    const liveSecrets = new Set(live.flatMap((entry) => [entry.secret, entry.secretRef]).filter((value): value is string => typeof value === "string" && value.trim().length > 0));
    const reused = sandbox.some((entry) => [entry.secret, entry.secretRef].some((value) => typeof value === "string" && value.trim().length > 0 && liveSecrets.has(value)));
    return reused ? ["SECRET_REUSED_ACROSS_ENVIRONMENTS"] : [];
};

export const buildCredentialSetCreatePayload = (
    draft: {
        gatewayCode: string;
        env: string;
        ownerType: string;
        ownerMerchantId?: string;
        externalMerchantId?: string;
        settlementTarget: string;
        providerSource?: string;
        providerEnvironment?: string;
    },
    entries: ReadonlyArray<{ key: string; type: string; value: string; isSecret: boolean }>,
): Record<string, unknown> => {
    if (draft.ownerType === "MERCHANT" && !(draft.ownerMerchantId ?? "").trim()) {
        throw new Error(providerValidationMessageKey("MERCHANT_OWNER_REQUIRED"));
    }
    return {
        gatewayCode: draft.gatewayCode.trim(),
        env: draft.env,
        ownerType: draft.ownerType,
        ...(draft.ownerType === "MERCHANT" && draft.ownerMerchantId?.trim() ? { ownerMerchantId: draft.ownerMerchantId.trim() } : {}),
        ...(draft.externalMerchantId?.trim() ? { externalMerchantId: draft.externalMerchantId.trim() } : {}),
        settlementTarget: draft.settlementTarget,
        entries: entries.map((entry) => ({ ...entry })),
        ...providerClassificationPayload({
            providerSource: parseProviderSource(draft.providerSource),
            providerEnvironment: parseProviderEnvironment(draft.providerEnvironment),
        }),
    };
};

export const routeEnvironmentPlane = (environment: unknown): ExecutionPlane => {
    const value = String(environment ?? "").trim().toLowerCase();
    if (value === "sandbox" || value === "test" || value === "uat") return "SANDBOX";
    if (value === "live") return "LIVE";
    return "UNKNOWN";
};

export const routeEnvironmentFromRecord = (route: Record<string, unknown>): string => {
    const direct = route.environment ?? route.env;
    if (typeof direct === "string" && direct.trim()) return direct.trim().toLowerCase();
    const scope = route.scope;
    if (scope && typeof scope === "object" && !Array.isArray(scope)) {
        const scoped = (scope as Record<string, unknown>).environment ?? (scope as Record<string, unknown>).env;
        if (typeof scoped === "string" && scoped.trim()) return scoped.trim().toLowerCase();
    }
    return "";
};

export const routeProviderIdentity = (route: Record<string, unknown>): ProviderIdentityInput | null => {
    const direct = providerIdentityInputFrom(route);
    if (direct) {
        return {
            family: String(route.railName ?? route.railCode ?? route.gatewayName ?? route.gatewayCode ?? ""),
            ...direct,
        };
    }
    const gateway = route.gateway;
    if (gateway && typeof gateway === "object") {
        const nested = providerIdentityInputFrom(gateway as Record<string, unknown>);
        if (nested) {
            return {
                family: String(route.railName ?? route.railCode ?? route.gatewayName ?? route.gatewayCode ?? ""),
                ...nested,
            };
        }
    }
    return null;
};

/// Route `environment` selects the execution plane (DB/core), not the provider environment.
/// Sandbox plane routes use `sandbox`; Live plane routes (including testing-server Live emulated
/// or opted-in official-sandbox integrations) use `live`.
export const routeEnvironmentForClassification = (
    _classification: AdminProviderClassification,
    plane: ExecutionPlane,
): "sandbox" | "live" => (plane === "SANDBOX" ? "sandbox" : "live");

export const routeEnvironmentForPlane = (plane: ExecutionPlane): "sandbox" | "live" =>
    plane === "SANDBOX" ? "sandbox" : "live";

export const validateRouteProviderSelection = (
    input: {
        environment?: string;
        providerSource?: string;
        providerEnvironment?: string;
        gatewayProviderSource?: string;
        gatewayProviderEnvironment?: string;
    },
    plane?: ExecutionPlane,
    options: { testingServer?: boolean; allowOfficialSandboxOnLive?: boolean } = {},
): ProviderValidationError[] => {
    const errors: ProviderValidationError[] = [];
    const routePlane = plane ?? routeEnvironmentPlane(input.environment);
    const classification: AdminProviderClassification = {
        providerSource: parseProviderSource(input.providerSource),
        providerEnvironment: parseProviderEnvironment(input.providerEnvironment),
    };
    errors.push(...validateAdminProviderClassification(classification, routePlane, options));
    const gatewaySource = parseProviderSource(input.gatewayProviderSource);
    const gatewayEnvironment = parseProviderEnvironment(input.gatewayProviderEnvironment);
    if (gatewaySource !== "UNKNOWN" && classification.providerSource && gatewaySource !== classification.providerSource) {
        errors.push("ROUTE_ENVIRONMENT_MISMATCH");
    }
    if (
        gatewayEnvironment !== "UNKNOWN" &&
        classification.providerEnvironment &&
        gatewayEnvironment !== classification.providerEnvironment
    ) {
        errors.push("ROUTE_ENVIRONMENT_MISMATCH");
    }
    return errors;
};

export const buildRouteCreatePayload = (
    form: {
        railId: string;
        gatewayId: string;
        environment: string;
        providerSource?: string;
        providerEnvironment?: string;
        gatewayProviderSource?: string;
        gatewayProviderEnvironment?: string;
        priority: number;
        limitAmount?: string;
        credentialPolicy?: string;
    },
    plane?: ExecutionPlane,
    options: { testingServer?: boolean; allowOfficialSandboxOnLive?: boolean } = {},
): Record<string, unknown> => {
    const routePlane = plane ?? routeEnvironmentPlane(form.environment);
    const errors = validateRouteProviderSelection(form, routePlane, options);
    if (errors.length > 0) {
        throw new Error(providerValidationMessageKey(errors[0]!));
    }
    const classification: AdminProviderClassification = {
        providerSource: parseProviderSource(form.providerSource),
        providerEnvironment: parseProviderEnvironment(form.providerEnvironment),
    };
    return {
        railId: form.railId,
        gatewayId: form.gatewayId,
        credentialPolicy: form.credentialPolicy || "PLATFORM",
        environment: form.environment || routeEnvironmentForPlane(routePlane),
        priority: Number(form.priority) || 0,
        ...(form.limitAmount?.trim() ? { limitAmount: form.limitAmount.trim() } : {}),
        ...providerClassificationPayload(classification),
    };
};

export const buildRoutePatchPayload = (
    form: {
        priority: number;
        weight: number;
        minAmount?: string;
        maxAmount?: string;
        dailyCapAmount?: string;
        status?: string;
        environment?: string;
        providerSource?: string;
        providerEnvironment?: string;
    },
    extras: Record<string, unknown> = {},
): Record<string, unknown> => {
    const payload: Record<string, unknown> = {
        priority: Number(form.priority) || 0,
        weight: Number(form.weight) || 1,
        ...(form.minAmount?.trim() ? { minAmount: form.minAmount.trim() } : {}),
        ...(form.maxAmount?.trim() ? { maxAmount: form.maxAmount.trim() } : {}),
        ...(form.dailyCapAmount?.trim() ? { dailyCapAmount: form.dailyCapAmount.trim() } : {}),
        ...extras,
        ...providerClassificationPayload({
            providerSource: parseProviderSource(form.providerSource),
            providerEnvironment: parseProviderEnvironment(form.providerEnvironment),
        }),
    };
    if (form.environment && ["sandbox", "test", "uat", "live"].includes(form.environment)) {
        payload.environment = form.environment;
    }
    return payload;
};
