import { dc } from "../lib/dc";
import { useLocale } from "../lib/locale";
import { PgIcon } from "../actions/PgIcon";
import { PgButton } from "../actions/PgButton";
import { PgAlert, type AlertTone } from "../feedback/PgAlert";
import { PgCard } from "../layout/PgLayout";
import { PgDescriptionList, type PgDescriptionItem } from "./PgDescriptionList";
import {
    PROVIDER_GLOSSARY,
    credentialStateLabelKey,
    executionPlaneLabelKey,
    normalizeProviderIdentity,
    parseCredentialState,
    parseExecutionPlane,
    parseProviderProvenance,
    parseProviderSource,
    parseProviderEnvironment,
    provenanceLabelKey,
    providerBadgeTone,
    providerEnvironmentLabelKey,
    providerEnvironmentTone,
    providerIdentitySummary,
    providerSourceLabelKey,
    type ExecutionPlane,
    type ProviderIdentityInput,
} from "../lib/providerIdentity";

const SOURCE_ICON: Record<string, string> = {
    EMULATED_FAKE_RAILS: "mdi-flask-outline",
    OFFICIAL_PROVIDER: "mdi-shield-check-outline",
    INTERNAL: "mdi-server-network",
    UNKNOWN: "mdi-help-circle-outline",
};

const ENVIRONMENT_ICON: Record<string, string> = {
    EMULATOR: "mdi-flask-empty-outline",
    SANDBOX: "mdi-server-network",
    PRODUCTION: "mdi-check-circle-outline",
    UNKNOWN: "mdi-help-circle-outline",
};

const PLANE_ICON: Record<string, string> = {
    SANDBOX: "mdi-flask-outline",
    LIVE: "mdi-check-circle-outline",
    UNKNOWN: "mdi-help-circle-outline",
};

const PLANE_TONE: Record<string, "warning" | "success" | "neutral"> = {
    SANDBOX: "warning",
    LIVE: "success",
    UNKNOWN: "neutral",
};

const pickProvider = (props: Record<string, any>): ProviderIdentityInput | null => {
    const flat: ProviderIdentityInput = {
        providerSource: props.providerSource ?? props.source ?? undefined,
        providerEnvironment: props.providerEnvironment ?? props.environment ?? undefined,
        executionPlane: props.executionPlane ?? props.plane ?? undefined,
        family: props.family ?? props.providerFamily ?? undefined,
        displayNameEn: props.displayNameEn,
        displayNameAr: props.displayNameAr,
        provenance: props.provenance,
        provenanceDetail: props.provenanceDetail,
        credentialState: props.credentialState,
        readiness: props.readiness ?? props.ready,
        badgeKey: props.badgeKey,
    };
    const hasFlat = Object.values(flat).some((value) => value !== undefined && value !== null && value !== "");
    if (props.provider && hasFlat) {
        return { ...(props.provider as ProviderIdentityInput), ...flat };
    }
    if (props.provider) return props.provider as ProviderIdentityInput;
    return hasFlat ? flat : null;
};

/**
 * Provider identity chip group. Shows the provider source (Emulated · Fake Rails /
 * Official provider), the provider environment (Emulator / Provider test API /
 * Provider live API) and, when requested, the execution plane. Every label is
 * translated through the portal catalogue; missing fields render as unclassified
 * and are never inferred from names or URLs.
 */
export const PgProviderBadge = dc(
    (
        props: Record<string, any>,
        _expose,
        { attrs },
    ) => {
        const { t, current } = useLocale();
        return () => {
            const input = pickProvider(props);
            const identity = normalizeProviderIdentity(input);
            const summary = providerIdentitySummary(input);
            const size = props.size === "sm" || props.size === "xs" || props.size === "small" ? "sm" : "md";
            const variant = props.variant === "subtle" ? "subtle" : props.variant === "pills" ? "pills" : "segmented";
            const badgeSizeClass = size === "sm" ? "pg-badge--sm" : "pg-badge--md";
            const showEnvironment = props.showEnvironment !== false;
            const showPlane = Boolean(props.showPlane);
            const showDisplayName = Boolean(props.showDisplayName);
            const locale = String(current?.value ?? "en");
            const displayName = locale === "ar" ? identity.displayNameAr : identity.displayNameEn;
            const sourceTone = providerBadgeTone(identity.source, identity.environment);
            const envTone = providerEnvironmentTone(identity.environment);
            const planeTone = PLANE_TONE[identity.executionPlane] ?? "neutral";
            return (
                <span
                    {...attrs}
                    class={[
                        "pg-provider-badge",
                        `pg-provider-badge--${variant}`,
                        `pg-provider-badge--${size}`,
                        `pg-provider-badge--tone-${sourceTone}`,
                        attrs.class,
                    ].filter(Boolean).join(" ")}
                    data-provider-source={identity.source}
                    data-provider-environment={identity.environment}
                    data-execution-plane={identity.executionPlane}
                    data-badge-key={identity.badgeKey}
                    data-variant={variant}
                    aria-label={summary.accessibleLabel}
                >
                    {showDisplayName ? <span class="pg-provider-badge__name">{displayName}</span> : null}
                    <span class="pg-provider-badge__track">
                        <span class={`pg-badge pg-badge--${sourceTone} ${badgeSizeClass} pg-provider-badge__segment`} data-part="source">
                            <PgIcon icon={SOURCE_ICON[identity.source] ?? SOURCE_ICON.UNKNOWN} size={size === "sm" ? 13 : 14} class="pg-provider-badge__icon" />
                            <span class="pg-badge__label">{t(providerSourceLabelKey(identity.source))}</span>
                        </span>
                        {showEnvironment ? (
                            <span class={`pg-badge pg-badge--${envTone} ${badgeSizeClass} pg-provider-badge__segment`} data-part="environment">
                                <PgIcon icon={ENVIRONMENT_ICON[identity.environment] ?? ENVIRONMENT_ICON.UNKNOWN} size={size === "sm" ? 12 : 13} class="pg-provider-badge__icon" />
                                <span class="pg-badge__label">{t(providerEnvironmentLabelKey(identity.environment))}</span>
                            </span>
                        ) : null}
                        {showPlane ? (
                            <span class={`pg-badge pg-badge--${planeTone} ${badgeSizeClass} pg-provider-badge__segment`} data-part="plane">
                                <span class={`pg-provider-badge__dot pg-provider-badge__dot--${planeTone}`} aria-hidden="true" />
                                <span class="pg-badge__label">{t(executionPlaneLabelKey(identity.executionPlane))}</span>
                            </span>
                        ) : null}
                    </span>
                </span>
            );
        };
    },
    {
        props: {
            provider: { type: Object, default: null },
            providerSource: { type: String, default: "" },
            source: { type: String, default: "" },
            providerEnvironment: { type: String, default: "" },
            environment: { type: String, default: "" },
            executionPlane: { type: String, default: "" },
            plane: { type: String, default: "" },
            family: { type: String, default: "" },
            providerFamily: { type: String, default: "" },
            displayNameEn: { type: String, default: "" },
            displayNameAr: { type: String, default: "" },
            provenance: { type: String, default: "" },
            provenanceDetail: { type: String, default: "" },
            credentialState: { type: String, default: "" },
            readiness: { type: [String, Boolean], default: "" },
            badgeKey: { type: String, default: "" },
            showEnvironment: { type: Boolean, default: true },
            showPlane: { type: Boolean, default: false },
            showDisplayName: { type: Boolean, default: false },
            size: { type: String, default: "md" },
            variant: { type: String, default: "segmented" },
        },
        inheritAttrs: true,
    },
);

export const ProviderBadge = PgProviderBadge;

/**
 * Persistent execution-plane banner. Sandbox uses the warning tone with the
 * canonical "Sandbox execution plane" title; Live uses a calm informational tone.
 * The exit action is supplied by the host layout so the package stays router-free.
 */
export const PgExecutionPlaneBanner = dc(
    (
        props: Record<string, any>,
        _expose,
        { attrs },
    ) => {
        const { t } = useLocale();
        return () => {
            const plane: ExecutionPlane = parseExecutionPlane(props.plane ?? props.executionPlane ?? "SANDBOX");
            const isSandbox = plane !== "LIVE";
            const tone: AlertTone = isSandbox ? "warning" : "info";
            const title =
                props.title ||
                t(isSandbox ? PROVIDER_GLOSSARY.sandboxExecutionPlane.key : PROVIDER_GLOSSARY.liveExecutionPlane.key);
            const subtitle =
                props.subtitle ||
                t(
                    isSandbox
                        ? "This section reads and writes the isolated Sandbox plane. Live data is never touched."
                        : "You are viewing Live production data.",
                );
            const exitLabel = props.exitLabel || t("Exit sandbox");
            return (
                <PgAlert
                    {...attrs}
                    tone={tone}
                    title={title}
                    compact={Boolean(props.compact)}
                    class={["pg-execution-plane-banner", attrs.class].filter(Boolean).join(" ")}
                    data-execution-plane={plane}
                    v-slots={{
                        actions: () => (
                            <>
                                <PgProviderBadge
                                    executionPlane={plane}
                                    providerSource={props.providerSource}
                                    providerEnvironment={props.providerEnvironment}
                                    family={props.family}
                                    showEnvironment={Boolean(props.providerSource && props.providerEnvironment)}
                                    showPlane={true}
                                    size="sm"
                                />
                                {typeof props.onExit === "function" ? (
                                    <PgButton size="sm" variant="outlined" onClick={() => props.onExit?.()}>
                                        {exitLabel}
                                    </PgButton>
                                ) : null}
                            </>
                        ),
                    }}
                >
                    <span>{subtitle}</span>
                </PgAlert>
            );
        };
    },
    {
        props: {
            plane: { type: String, default: "SANDBOX" },
            executionPlane: { type: String, default: "" },
            title: { type: String, default: "" },
            subtitle: { type: String, default: "" },
            compact: { type: Boolean, default: false },
            exitLabel: { type: String, default: "" },
            onExit: { type: Function as unknown as () => (() => void) | undefined, default: undefined },
            providerSource: { type: String, default: "" },
            providerEnvironment: { type: String, default: "" },
            family: { type: String, default: "" },
        },
        inheritAttrs: true,
    },
);

export const ExecutionPlaneBanner = PgExecutionPlaneBanner;

/**
 * Provider identity summary card for gateway, credential, route and attempt
 * detail views. Renders display name, badges, provenance, credential state and
 * readiness derived from explicit fields only.
 */
export const PgProviderSummaryCard = dc(
    (
        props: Record<string, any>,
        _expose,
        { attrs },
    ) => {
        const { t, current } = useLocale();
        return () => {
            const input = pickProvider(props);
            const identity = normalizeProviderIdentity(input);
            const locale = String(current?.value ?? "en");
            const displayName = locale === "ar" ? identity.displayNameAr : identity.displayNameEn;
            const rows: PgDescriptionItem[] = [
                { label: t(PROVIDER_GLOSSARY.sourceLabel.key), value: t(providerSourceLabelKey(identity.source)) },
                { label: t(PROVIDER_GLOSSARY.environmentLabel.key), value: t(providerEnvironmentLabelKey(identity.environment)) },
                { label: t(PROVIDER_GLOSSARY.executionPlaneLabel.key), value: t(executionPlaneLabelKey(identity.executionPlane)) },
                {
                    label: t(PROVIDER_GLOSSARY.provenanceLabel.key),
                    value: identity.provenance
                        ? identity.provenanceDetail
                            ? `${t(provenanceLabelKey(identity.provenance))} (${identity.provenanceDetail})`
                            : t(provenanceLabelKey(identity.provenance))
                        : t(PROVIDER_GLOSSARY.unknownProvenance.key),
                },
                {
                    label: t(PROVIDER_GLOSSARY.credentialStateLabel.key),
                    value: t(credentialStateLabelKey(identity.credentialState)),
                },
                {
                    label: t(PROVIDER_GLOSSARY.readinessLabel.key),
                    value: identity.readiness || "—",
                },
            ];
            const providedRows = typeof props.rows === "number" ? props.rows : 2;
            return (
                <PgCard
                    {...attrs}
                    title={props.title || t(PROVIDER_GLOSSARY.identityLabel.key)}
                    subtitle={props.subtitle || displayName}
                    class={["pg-provider-summary-card", attrs.class].filter(Boolean).join(" ")}
                    data-provider-source={identity.source}
                    data-provider-environment={identity.environment}
                    data-execution-plane={identity.executionPlane}
                    data-badge-key={identity.badgeKey}
                >
                    <div class="pg-provider-summary-card__body">
                        <div class="pg-provider-summary-card__head">
                            <span class="pg-provider-summary-card__name">{displayName}</span>
                            <PgProviderBadge
                                provider={input}
                                showEnvironment={true}
                                showPlane={true}
                                size="sm"
                            />
                        </div>
                        <PgDescriptionList items={rows} columns={providedRows} />
                    </div>
                </PgCard>
            );
        };
    },
    {
        props: {
            provider: { type: Object, default: null },
            providerSource: { type: String, default: "" },
            source: { type: String, default: "" },
            providerEnvironment: { type: String, default: "" },
            environment: { type: String, default: "" },
            executionPlane: { type: String, default: "" },
            plane: { type: String, default: "" },
            family: { type: String, default: "" },
            providerFamily: { type: String, default: "" },
            displayNameEn: { type: String, default: "" },
            displayNameAr: { type: String, default: "" },
            provenance: { type: String, default: "" },
            provenanceDetail: { type: String, default: "" },
            credentialState: { type: String, default: "" },
            readiness: { type: [String, Boolean], default: "" },
            badgeKey: { type: String, default: "" },
            title: { type: String, default: "" },
            subtitle: { type: String, default: "" },
            rows: { type: Number, default: 2 },
        },
        inheritAttrs: true,
    },
);

export const ProviderSummaryCard = PgProviderSummaryCard;

/** Parses a loose provider payload from an API response without guessing missing fields. */
export const useProviderIdentity = (input: ProviderIdentityInput | null | undefined) => normalizeProviderIdentity(input);

// Re-export the parsers used by portal payload helpers so callers can validate
// form values with the same vocabulary.
export { parseProviderSource, parseProviderEnvironment, parseExecutionPlane, parseProviderProvenance, parseCredentialState };
