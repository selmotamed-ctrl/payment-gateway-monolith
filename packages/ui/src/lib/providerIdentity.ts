/**
 * Shared provider identity vocabulary and tolerant normalization helpers.
 *
 * Four independent concepts are modelled here, matching the deployment, core and
 * edge policy contract:
 * - execution plane: `LIVE` or `SANDBOX`
 * - provider source: `EMULATED_FAKE_RAILS` or `OFFICIAL_PROVIDER`
 * - provider environment: `EMULATOR`, `SANDBOX` or `PRODUCTION`
 * - credential/readiness/provenance metadata attached to the integration
 *
 * Nothing in this module infers a provider source or environment from a name,
 * URL, link prefix or legacy environment enum. Unknown values stay explicitly
 * unclassified so the UI can fail visibly instead of guessing.
 */

export type ProviderSource = "EMULATED_FAKE_RAILS" | "OFFICIAL_PROVIDER" | "INTERNAL" | "UNKNOWN";
export type ProviderEnvironment = "EMULATOR" | "SANDBOX" | "PRODUCTION" | "UNKNOWN";
export type ExecutionPlane = "LIVE" | "SANDBOX" | "UNKNOWN";
export type ProviderCredentialState = "UNTESTED" | "VERIFIED" | "FAILING" | "REVOKED" | "EXPIRED" | "UNKNOWN";
export type ProviderProvenance = "MANUAL" | "PROVIDER_IMPORT" | "EMULATOR_FIXTURE" | "SEED" | "UNKNOWN";

export interface ProviderIdentityInput {
    provider?: ProviderIdentityInput | null;
    providerIdentity?: ProviderIdentityInput | null;
    provider_identity?: ProviderIdentityInput | null;
    family?: unknown;
    providerFamily?: unknown;
    provider_family?: unknown;
    displayNameEn?: unknown;
    display_name_en?: unknown;
    displayNameAr?: unknown;
    display_name_ar?: unknown;
    providerSource?: unknown;
    provider_source?: unknown;
    source?: unknown;
    providerEnvironment?: unknown;
    provider_environment?: unknown;
    environment?: unknown;
    executionPlane?: unknown;
    execution_plane?: unknown;
    plane?: unknown;
    badgeKey?: unknown;
    badge_key?: unknown;
    provenance?: unknown;
    provenanceDetail?: unknown;
    provenance_detail?: unknown;
    credentialState?: unknown;
    credential_state?: unknown;
    readiness?: unknown;
    ready?: unknown;
    code?: unknown;
    name?: unknown;
}

export interface ProviderIdentity {
    family: string;
    displayNameEn: string;
    displayNameAr: string;
    source: ProviderSource;
    environment: ProviderEnvironment;
    executionPlane: ExecutionPlane;
    badgeKey: string;
    provenance: ProviderProvenance | null;
    provenanceDetail: string | null;
    credentialState: ProviderCredentialState | null;
    readiness: string | null;
}

export interface ProviderIdentityMeta {
    /** Canonical English catalogue key / English label. */
    key: string;
    en: string;
    ar: string;
}

/**
 * Canonical EN/AR provider glossary. Every provider surface renders these keys
 * through the portal translator, so the same English key maps to the approved
 * Arabic wording in admin, merchant and checkout catalogues.
 */
export const PROVIDER_GLOSSARY = {
    emulatedFakeRails: { key: "Emulated · Fake Rails", en: "Emulated · Fake Rails", ar: "محاكي · Fake Rails" },
    officialProvider: { key: "Official provider", en: "Official provider", ar: "مزوّد رسمي" },
    internalAdapter: { key: "Internal adapter", en: "Internal adapter", ar: "محوّل داخلي" },
    unclassifiedProvider: { key: "Unclassified provider", en: "Unclassified provider", ar: "مزوّد غير مصنّف" },
    emulator: { key: "Emulator", en: "Emulator", ar: "المحاكي" },
    providerTestApi: { key: "Provider test API", en: "Provider test API", ar: "واجهة الاختبار الرسمية للمزوّد" },
    providerLiveApi: { key: "Provider live API", en: "Provider live API", ar: "واجهة الإنتاج الرسمية للمزوّد" },
    unclassifiedEnvironment: { key: "Unclassified environment", en: "Unclassified environment", ar: "بيئة غير مصنّفة" },
    officialSandbox: { key: "Official sandbox", en: "Official sandbox", ar: "بيئة الاختبار الرسمية" },
    production: { key: "Production", en: "Production", ar: "الإنتاج" },
    sandboxPlane: { key: "Sandbox plane", en: "Sandbox plane", ar: "مستوى بيئة الاختبار" },
    livePlane: { key: "Live plane", en: "Live plane", ar: "مستوى الإنتاج" },
    unknownExecutionPlane: { key: "Unknown execution plane", en: "Unknown execution plane", ar: "مستوى تنفيذ غير معروف" },
    sandboxExecutionPlane: { key: "Sandbox execution plane", en: "Sandbox execution plane", ar: "مستوى تنفيذ بيئة الاختبار" },
    liveExecutionPlane: { key: "Live execution plane", en: "Live execution plane", ar: "مستوى تنفيذ الإنتاج" },
    testModeNotice: {
        key: "Test mode — no real money will be charged",
        en: "Test mode — no real money will be charged",
        ar: "وضع الاختبار — لن يتم خصم أموال حقيقية",
    },
    testHelper: { key: "Test helper", en: "Test helper", ar: "مساعد الاختبار" },
    emulatorFixture: { key: "Emulator fixture", en: "Emulator fixture", ar: "قالب المحاكي" },
    providerImport: { key: "Provider import", en: "Provider import", ar: "استيراد المزوّد" },
    seededProvenance: { key: "Seeded provenance", en: "Seeded provenance", ar: "مصدر من البذرة" },
    manualProvenance: { key: "Manual provenance", en: "Manual provenance", ar: "إدخال يدوي" },
    unknownProvenance: { key: "Unknown provenance", en: "Unknown provenance", ar: "مصدر غير معروف" },
    credentialUntested: { key: "Untested credential", en: "Untested credential", ar: "بيانات اعتماد غير مختبرة" },
    credentialVerified: { key: "Verified credential", en: "Verified credential", ar: "بيانات اعتماد متحقق منها" },
    credentialFailing: { key: "Failing credential", en: "Failing credential", ar: "بيانات اعتماد فاشلة" },
    credentialRevoked: { key: "Revoked credential", en: "Revoked credential", ar: "بيانات اعتماد ملغاة" },
    credentialExpired: { key: "Expired credential", en: "Expired credential", ar: "بيانات اعتماد منتهية" },
    sourceLabel: { key: "Provider source", en: "Provider source", ar: "مصدر المزوّد" },
    environmentLabel: { key: "Provider environment", en: "Provider environment", ar: "بيئة المزوّد" },
    executionPlaneLabel: { key: "Execution plane", en: "Execution plane", ar: "مستوى التنفيذ" },
    provenanceLabel: { key: "Provenance", en: "Provenance", ar: "المصدر" },
    credentialStateLabel: { key: "Credential state", en: "Credential state", ar: "حالة بيانات الاعتماد" },
    readinessLabel: { key: "Readiness", en: "Readiness", ar: "الجاهزية" },
    identityLabel: { key: "Provider identity", en: "Provider identity", ar: "هوية المزوّد" },
} as const satisfies Record<string, ProviderIdentityMeta>;

/** Flat list of the EN/AR glossary keys for catalogue tests and i18n checks. */
export const PROVIDER_GLOSSARY_KEYS: readonly ProviderIdentityMeta[] = Object.values(PROVIDER_GLOSSARY);

export const PROVIDER_ENVIRONMENT_OPTIONS = ["EMULATOR", "SANDBOX", "PRODUCTION"] as const;
export const PROVIDER_SOURCE_OPTIONS = ["EMULATED_FAKE_RAILS", "OFFICIAL_PROVIDER"] as const;
export const PROVIDER_CREDENTIAL_STATES = ["UNTESTED", "VERIFIED", "FAILING", "REVOKED", "EXPIRED"] as const;

const normaliseToken = (raw: unknown): string =>
    String(raw ?? "")
        .trim()
        .replace(/[-\s]+/g, "_")
        .replace(/_+/g, "_")
        .toUpperCase();

export const parseProviderSource = (raw: unknown): ProviderSource => {
    switch (normaliseToken(raw)) {
        case "EMULATED_FAKE_RAILS":
        case "EMULATED":
        case "FAKE_RAILS":
        case "EMULATOR":
            return "EMULATED_FAKE_RAILS";
        case "OFFICIAL_PROVIDER":
        case "OFFICIAL":
            return "OFFICIAL_PROVIDER";
        case "INTERNAL":
        case "INTERNAL_ADAPTER":
            return "INTERNAL";
        default:
            return "UNKNOWN";
    }
};

export const parseProviderEnvironment = (raw: unknown): ProviderEnvironment => {
    switch (normaliseToken(raw)) {
        case "EMULATOR":
        case "EMULATED":
        case "FAKE_RAILS":
            return "EMULATOR";
        case "SANDBOX":
        case "TEST":
            return "SANDBOX";
        case "PRODUCTION":
        case "PROD":
            return "PRODUCTION";
        default:
            return "UNKNOWN";
    }
};

export const parseExecutionPlane = (raw: unknown): ExecutionPlane => {
    switch (normaliseToken(raw)) {
        case "LIVE":
            return "LIVE";
        case "SANDBOX":
            return "SANDBOX";
        default:
            return "UNKNOWN";
    }
};

export const parseProviderProvenance = (raw: unknown): ProviderProvenance | null => {
    const token = normaliseToken(raw);
    if (!token) return null;
    switch (token) {
        case "MANUAL":
        case "ADMIN":
        case "OPERATOR":
            return "MANUAL";
        case "PROVIDER_IMPORT":
        case "IMPORT":
        case "AI_IMPORT":
        case "SPEC_IMPORT":
            return "PROVIDER_IMPORT";
        case "EMULATOR_FIXTURE":
        case "FIXTURE":
        case "EMULATOR":
        case "FAKE_RAILS_FIXTURE":
            return "EMULATOR_FIXTURE";
        case "SEED":
        case "SEEDED":
            return "SEED";
        default:
            return "UNKNOWN";
    }
};

export const parseCredentialState = (raw: unknown): ProviderCredentialState | null => {
    const token = normaliseToken(raw);
    if (!token) return null;
    switch (token) {
        case "UNTESTED":
            return "UNTESTED";
        case "VERIFIED":
        case "VALID":
            return "VERIFIED";
        case "FAILING":
        case "FAILED":
            return "FAILING";
        case "REVOKED":
            return "REVOKED";
        case "EXPIRED":
            return "EXPIRED";
        default:
            return "UNKNOWN";
    }
};

const stringOrNull = (raw: unknown): string | null => {
    if (raw === null || raw === undefined) return null;
    const text = String(raw).trim();
    return text.length > 0 ? text : null;
};

const embeddedIdentity = (input: ProviderIdentityInput | null | undefined): ProviderIdentityInput =>
    input?.providerIdentity ?? input?.provider_identity ?? input?.provider ?? input ?? {};

export const providerSourceLabelKey = (source: ProviderSource): string => {
    switch (source) {
        case "EMULATED_FAKE_RAILS":
            return PROVIDER_GLOSSARY.emulatedFakeRails.key;
        case "OFFICIAL_PROVIDER":
            return PROVIDER_GLOSSARY.officialProvider.key;
        case "INTERNAL":
            return PROVIDER_GLOSSARY.internalAdapter.key;
        default:
            return PROVIDER_GLOSSARY.unclassifiedProvider.key;
    }
};

export const providerEnvironmentLabelKey = (environment: ProviderEnvironment): string => {
    switch (environment) {
        case "EMULATOR":
            return PROVIDER_GLOSSARY.emulator.key;
        case "SANDBOX":
            return PROVIDER_GLOSSARY.providerTestApi.key;
        case "PRODUCTION":
            return PROVIDER_GLOSSARY.providerLiveApi.key;
        default:
            return PROVIDER_GLOSSARY.unclassifiedEnvironment.key;
    }
};

export const executionPlaneLabelKey = (plane: ExecutionPlane): string => {
    switch (plane) {
        case "LIVE":
            return PROVIDER_GLOSSARY.livePlane.key;
        case "SANDBOX":
            return PROVIDER_GLOSSARY.sandboxPlane.key;
        default:
            return PROVIDER_GLOSSARY.unknownExecutionPlane.key;
    }
};

export const provenanceLabelKey = (provenance: ProviderProvenance | null): string => {
    switch (provenance) {
        case "EMULATOR_FIXTURE":
            return PROVIDER_GLOSSARY.emulatorFixture.key;
        case "PROVIDER_IMPORT":
            return PROVIDER_GLOSSARY.providerImport.key;
        case "SEED":
            return PROVIDER_GLOSSARY.seededProvenance.key;
        case "MANUAL":
            return PROVIDER_GLOSSARY.manualProvenance.key;
        default:
            return PROVIDER_GLOSSARY.unknownProvenance.key;
    }
};

export const credentialStateLabelKey = (state: ProviderCredentialState | null): string => {
    switch (state) {
        case "VERIFIED":
            return PROVIDER_GLOSSARY.credentialVerified.key;
        case "FAILING":
            return PROVIDER_GLOSSARY.credentialFailing.key;
        case "REVOKED":
            return PROVIDER_GLOSSARY.credentialRevoked.key;
        case "EXPIRED":
            return PROVIDER_GLOSSARY.credentialExpired.key;
        default:
            return PROVIDER_GLOSSARY.credentialUntested.key;
    }
};

const displaySuffixEn = (environment: ProviderEnvironment): string => {
    switch (environment) {
        case "EMULATOR":
            return "Emulator";
        case "SANDBOX":
            return "Sandbox";
        case "PRODUCTION":
            return "Live";
        default:
            return "";
    }
};

const displaySuffixAr = (environment: ProviderEnvironment): string => {
    switch (environment) {
        case "EMULATOR":
            return "المحاكي";
        case "SANDBOX":
            return "بيئة الاختبار الرسمية";
        case "PRODUCTION":
            return "الإنتاج";
        default:
            return "";
    }
};

export const providerBadgeKey = (source: ProviderSource, environment: ProviderEnvironment): string => {
    if (source === "EMULATED_FAKE_RAILS" && environment === "EMULATOR") return "emulated";
    if (source === "OFFICIAL_PROVIDER" && environment === "SANDBOX") return "official-sandbox";
    if (source === "OFFICIAL_PROVIDER" && environment === "PRODUCTION") return "official-live";
    if (source === "INTERNAL") return "internal";
    return "unclassified";
};

export const providerBadgeTone = (source: ProviderSource, environment: ProviderEnvironment): "warning" | "info" | "success" | "neutral" => {
    if (source === "EMULATED_FAKE_RAILS") return "warning";
    if (source === "OFFICIAL_PROVIDER" && environment === "SANDBOX") return "info";
    if (source === "OFFICIAL_PROVIDER" && environment === "PRODUCTION") return "success";
    return "neutral";
};

export const providerEnvironmentTone = (environment: ProviderEnvironment): "warning" | "info" | "success" | "neutral" => {
    if (environment === "EMULATOR") return "warning";
    if (environment === "SANDBOX") return "info";
    if (environment === "PRODUCTION") return "success";
    return "neutral";
};

export const normalizeProviderIdentity = (input: ProviderIdentityInput | null | undefined): ProviderIdentity => {
    const sourceInput = embeddedIdentity(input);
    const identity = input ?? {};
    const family =
        stringOrNull(sourceInput.family) ??
        stringOrNull(sourceInput.providerFamily) ??
        stringOrNull(sourceInput.provider_family) ??
        stringOrNull(identity.family) ??
        stringOrNull(identity.providerFamily) ??
        stringOrNull(identity.provider_family) ??
        stringOrNull(identity.code) ??
        stringOrNull(identity.name) ??
        "";
    const source = parseProviderSource(
        sourceInput.providerSource ?? sourceInput.provider_source ?? sourceInput.source ??
            identity.providerSource ?? identity.provider_source ?? identity.source,
    );
    const environment = parseProviderEnvironment(
        sourceInput.providerEnvironment ?? sourceInput.provider_environment ?? sourceInput.environment ??
            identity.providerEnvironment ?? identity.provider_environment ?? identity.environment,
    );
    const executionPlane = parseExecutionPlane(
        sourceInput.executionPlane ?? sourceInput.execution_plane ?? sourceInput.plane ??
            identity.executionPlane ?? identity.execution_plane ?? identity.plane,
    );
    const explicitEn = stringOrNull(
        sourceInput.displayNameEn ?? sourceInput.display_name_en ?? identity.displayNameEn ?? identity.display_name_en,
    );
    const explicitAr = stringOrNull(
        sourceInput.displayNameAr ?? sourceInput.display_name_ar ?? identity.displayNameAr ?? identity.display_name_ar,
    );
    const baseName = family || (explicitEn ?? explicitAr ?? PROVIDER_GLOSSARY.unclassifiedProvider.en);
    const suffixEn = displaySuffixEn(environment);
    const suffixAr = displaySuffixAr(environment);
    const displayNameEn = explicitEn ?? (suffixEn && !baseName.includes(`— ${suffixEn}`) ? `${baseName} — ${suffixEn}` : baseName);
    const displayNameAr = explicitAr ?? (suffixAr && !baseName.includes(`— ${suffixAr}`) ? `${baseName} — ${suffixAr}` : baseName);
    const badgeKeyRaw = stringOrNull(sourceInput.badgeKey ?? sourceInput.badge_key ?? identity.badgeKey ?? identity.badge_key);
    const provenance = parseProviderProvenance(
        sourceInput.provenance ?? identity.provenance,
    );
    const credentialState = parseCredentialState(
        sourceInput.credentialState ?? sourceInput.credential_state ??
            identity.credentialState ?? identity.credential_state,
    );
    const ready = sourceInput.ready ?? identity.ready;
    const readinessRaw = sourceInput.readiness ?? identity.readiness;
    const readiness =
        typeof ready === "boolean" ? (ready ? "READY" : "NOT_READY") : stringOrNull(readinessRaw);
    return {
        family,
        displayNameEn,
        displayNameAr,
        source,
        environment,
        executionPlane,
        badgeKey: badgeKeyRaw ?? providerBadgeKey(source, environment),
        provenance,
        provenanceDetail: stringOrNull(sourceInput.provenanceDetail ?? sourceInput.provenance_detail ?? identity.provenanceDetail ?? identity.provenance_detail),
        credentialState,
        readiness,
    };
};

/** Localized display name derived from explicit identity fields (never from URLs/prefixes). */
export const providerDisplayName = (input: ProviderIdentityInput | null | undefined, locale: string = "en"): string => {
    const identity = normalizeProviderIdentity(input);
    return locale === "ar" ? identity.displayNameAr : identity.displayNameEn;
};

/** Localized source/environment/plane labels without needing a Vue i18n host. */
export const providerLabels = (input: ProviderIdentityInput | null | undefined, locale: string = "en") => {
    const identity = normalizeProviderIdentity(input);
    const byKey = new Map(PROVIDER_GLOSSARY_KEYS.map((entry) => [entry.key, locale === "ar" ? entry.ar : entry.en]));
    const label = (key: string) => byKey.get(key) ?? key;
    return {
        identity,
        displayName: locale === "ar" ? identity.displayNameAr : identity.displayNameEn,
        source: label(providerSourceLabelKey(identity.source)),
        environment: label(providerEnvironmentLabelKey(identity.environment)),
        executionPlane: label(executionPlaneLabelKey(identity.executionPlane)),
        provenance: identity.provenance ? label(provenanceLabelKey(identity.provenance)) : "",
        credentialState: identity.credentialState ? label(credentialStateLabelKey(identity.credentialState)) : "",
        badgeTone: providerBadgeTone(identity.source, identity.environment),
        environmentTone: providerEnvironmentTone(identity.environment),
    };
};

/**
 * Display rules from the redesign plan:
 * - never render emulator/official labels without their environment and plane context;
 * - missing explicit classification is rendered as unclassified instead of guessed.
 */
export const providerIdentitySummary = (input: ProviderIdentityInput | null | undefined, locale: string = "en") => {
    const labels = providerLabels(input, locale);
    return {
        ...labels,
        parts: [labels.displayName, labels.source, labels.environment, labels.executionPlane].filter(Boolean),
        accessibleLabel: [labels.displayName, labels.source, labels.environment, labels.executionPlane].filter(Boolean).join(" · "),
    };
};

export const providerAllowsEmulatorControls = (input: ProviderIdentityInput | null | undefined): boolean => {
    const identity = normalizeProviderIdentity(input);
    return identity.source === "EMULATED_FAKE_RAILS" && identity.environment === "EMULATOR";
};

export interface ProviderClassOption {
    source: ProviderSource;
    environment: ProviderEnvironment;
    badgeKey: string;
    sourceLabelKey: string;
    environmentLabelKey: string;
    tone: "warning" | "info" | "success" | "neutral";
}

/**
 * Legal provider classes for a portal selection context. Sandbox supports the
 * emulated provider and official provider sandbox APIs. Live accepts official
 * production only; an attested testing server additionally allows emulated (and
 * official sandbox when explicitly policy-enabled).
 */
export const providerClassOptions = (
    plane: ExecutionPlane,
    options: { testingServer?: boolean; allowOfficialSandboxOnLive?: boolean } = {},
): ProviderClassOption[] => {
    const built = (source: ProviderSource, environment: ProviderEnvironment): ProviderClassOption => ({
        source,
        environment,
        badgeKey: providerBadgeKey(source, environment),
        sourceLabelKey: providerSourceLabelKey(source),
        environmentLabelKey: providerEnvironmentLabelKey(environment),
        tone: providerBadgeTone(source, environment),
    });
    if (plane === "SANDBOX") {
        return [
            built("EMULATED_FAKE_RAILS", "EMULATOR"),
            built("OFFICIAL_PROVIDER", "SANDBOX"),
        ];
    }
    if (plane === "LIVE") {
        const classes = [built("OFFICIAL_PROVIDER", "PRODUCTION")];
        if (options.testingServer) {
            classes.unshift(built("EMULATED_FAKE_RAILS", "EMULATOR"));
            if (options.allowOfficialSandboxOnLive) {
                classes.splice(1, 0, built("OFFICIAL_PROVIDER", "SANDBOX"));
            }
        }
        return classes;
    }
    return [];
};

/** Validation errors for a selected provider class on a plane (empty when legal). */
export const validateProviderClass = (
    source: unknown,
    environment: unknown,
    plane: ExecutionPlane,
    options: { testingServer?: boolean; allowOfficialSandboxOnLive?: boolean } = {},
): string[] => {
    const parsedSource = parseProviderSource(source);
    const parsedEnvironment = parseProviderEnvironment(environment);
    const errors: string[] = [];
    if (parsedSource === "UNKNOWN") errors.push("PROVIDER_SOURCE_REQUIRED");
    if (parsedEnvironment === "UNKNOWN") errors.push("PROVIDER_ENVIRONMENT_REQUIRED");
    if (errors.length > 0) return errors;
    const legalPair =
        (parsedSource === "EMULATED_FAKE_RAILS" && parsedEnvironment === "EMULATOR") ||
        (parsedSource === "OFFICIAL_PROVIDER" &&
            (parsedEnvironment === "SANDBOX" || parsedEnvironment === "PRODUCTION"));
    if (!legalPair) {
        errors.push("PROVIDER_CLASS_ILLEGAL_PAIR");
        return errors;
    }
    const allowed = providerClassOptions(plane, options).some(
        (entry) => entry.source === parsedSource && entry.environment === parsedEnvironment,
    );
    if (!allowed) errors.push("PROVIDER_CLASS_FORBIDDEN_ON_PLANE");
    return errors;
};
