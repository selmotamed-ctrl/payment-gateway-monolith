/**
 * Deterministic validation for provider contract manifests.
 *
 * `validateManifest` validates a single manifest's shape and internal consistency.
 * `validateManifestSet` additionally proves coverage against the Fake Rails descriptor catalogue
 * and the production blueprint gateway catalogue.
 */
import {
    COLLECTION_MODES,
    FLOW_PHASES,
    MANIFEST_SCHEMA_VERSION,
    REQUIRED_OPERATIONS,
    type ProviderManifest,
    type RuntimeDescriptor,
    type BlueprintGatewayCoverage,
    type ManifestFile,
} from "./types";
import { providerCodeMatches } from "./catalog";

const isObject = (value: unknown): value is Record<string, unknown> =>
    typeof value === "object" && value !== null && !Array.isArray(value);

const isNonEmptyString = (value: unknown): value is string =>
    typeof value === "string" && value.trim().length > 0;

const isStringArray = (value: unknown): value is string[] =>
    Array.isArray(value) && value.every((entry) => typeof entry === "string");

const isNonEmptyStringArray = (value: unknown): value is string[] =>
    isStringArray(value) && value.length > 0;

const HTTP_METHODS = new Set(["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"]);
const OPERATION_IDS = new Set<string>(REQUIRED_OPERATIONS);
const PHASE_IDS = new Set<string>(FLOW_PHASES);
const COLLECTION_MODE_IDS = new Set<string>(COLLECTION_MODES);

export interface ValidateManifestOptions {
    expectedCode?: string;
    expectedContractVersion?: string;
}

/** Validates one manifest and returns human-readable issues (empty means valid). */
export function validateManifest(
    value: unknown,
    options: ValidateManifestOptions = {},
): string[] {
    const issues: string[] = [];
    const fail = (path: string, message: string): void => {
        issues.push(`${path}: ${message}`);
    };
    if (!isObject(value)) return ["manifest: expected a JSON object"];

    if (value.schemaVersion !== MANIFEST_SCHEMA_VERSION) {
        fail("schemaVersion", `expected '${MANIFEST_SCHEMA_VERSION}', got ${JSON.stringify(value.schemaVersion)}`);
    }
    if (typeof value.contractVersion !== "string" || !/^v\d+$/.test(value.contractVersion)) {
        fail("contractVersion", `expected a version like 'v1', got ${JSON.stringify(value.contractVersion)}`);
    }
    if (
        options.expectedContractVersion &&
        value.contractVersion !== options.expectedContractVersion
    ) {
        fail("contractVersion", `expected directory version '${options.expectedContractVersion}'`);
    }

    /* provider ------------------------------------------------------------------------------ */
    const provider = value.provider;
    if (!isObject(provider)) {
        fail("provider", "expected an object");
    } else {
        if (!isNonEmptyString(provider.code)) fail("provider.code", "expected a non-empty string");
        if (
            options.expectedCode &&
            typeof provider.code === "string" &&
            provider.code !== options.expectedCode
        ) {
            fail("provider.code", `expected '${options.expectedCode}' to match its directory`);
        }
        if (!isNonEmptyString(provider.family)) fail("provider.family", "expected a non-empty string");
        if (!isNonEmptyStringArray(provider.gatewayCodes)) {
            fail("provider.gatewayCodes", "expected a non-empty string array");
        }
        if (!isNonEmptyString(provider.railCode)) fail("provider.railCode", "expected a non-empty string");
        if (!isNonEmptyStringArray(provider.aliases)) {
            fail("provider.aliases", "expected a non-empty string array");
        }
        const displayName = provider.displayName;
        if (!isObject(displayName)) {
            fail("provider.displayName", "expected an object");
        } else {
            if (!isNonEmptyString(displayName.en)) fail("provider.displayName.en", "expected English display name");
            if (!isNonEmptyString(displayName.ar)) fail("provider.displayName.ar", "expected Arabic display name");
        }
        for (const key of [
            "operator",
            "country",
            "kind",
            "status",
            "description",
            "basePath",
            "providerBasePath",
        ]) {
            if (!isNonEmptyString(provider[key])) fail(`provider.${key}`, "expected a non-empty string");
        }
        if (!isStringArray(provider.blueprintKeys)) fail("provider.blueprintKeys", "expected string array");
        if (
            provider.blueprintRailCode !== null &&
            !isNonEmptyString(provider.blueprintRailCode)
        ) {
            fail("provider.blueprintRailCode", "expected null or a non-empty string");
        }
        if (!isObject(provider.descriptor)) {
            fail("provider.descriptor", "expected an object");
        } else {
            if (!isNonEmptyString(provider.descriptor.name)) fail("provider.descriptor.name", "expected string");
            if (!isNonEmptyString(provider.descriptor.defaultOtp)) {
                fail("provider.descriptor.defaultOtp", "expected string");
            }
            if (
                typeof provider.descriptor.otpLength !== "number" ||
                !Number.isInteger(provider.descriptor.otpLength) ||
                provider.descriptor.otpLength < 4
            ) {
                fail("provider.descriptor.otpLength", "expected integer >= 4");
            }
            if (!isNonEmptyStringArray(provider.descriptor.collectionModes)) {
                fail("provider.descriptor.collectionModes", "expected non-empty string array");
            }
            if (!isStringArray(provider.descriptor.aliases)) {
                fail("provider.descriptor.aliases", "expected string array");
            }
        }
    }

    /* capabilities -------------------------------------------------------------------------- */
    const capabilities = value.capabilities;
    if (!isObject(capabilities)) {
        fail("capabilities", "expected an object");
    } else {
        if (!isNonEmptyStringArray(capabilities.collectionModes)) {
            fail("capabilities.collectionModes", "expected a non-empty collection mode list");
        } else {
            for (const mode of capabilities.collectionModes) {
                if (!COLLECTION_MODE_IDS.has(mode)) {
                    fail("capabilities.collectionModes", `unknown collection mode '${mode}'`);
                }
            }
        }
        if (!Array.isArray(capabilities.collectionModeDetails) || capabilities.collectionModeDetails.length === 0) {
            fail("capabilities.collectionModeDetails", "expected a non-empty array");
        } else {
            capabilities.collectionModeDetails.forEach((entry, index) => {
                if (!isObject(entry)) {
                    fail(`capabilities.collectionModeDetails[${index}]`, "expected object");
                    return;
                }
                if (!isNonEmptyString(entry.mode)) fail(`capabilities.collectionModeDetails[${index}].mode`, "expected string");
                if (!isNonEmptyString(entry.description)) {
                    fail(`capabilities.collectionModeDetails[${index}].description`, "expected string");
                }
                if (!isNonEmptyString(entry.customerAction)) {
                    fail(`capabilities.collectionModeDetails[${index}].customerAction`, "expected string");
                }
            });
        }
        if (!isObject(capabilities.operations)) {
            fail("capabilities.operations", "expected object");
        } else {
            for (const operation of REQUIRED_OPERATIONS) {
                if (typeof capabilities.operations[operation] !== "boolean") {
                    fail(`capabilities.operations.${operation}`, "expected boolean capability flag");
                }
            }
        }
        if (!isObject(capabilities.features)) {
            fail("capabilities.features", "expected object");
        } else {
            for (const [key, flag] of Object.entries(capabilities.features)) {
                if (typeof flag !== "boolean") fail(`capabilities.features.${key}`, "expected boolean");
            }
        }
    }

    /* auth profiles ------------------------------------------------------------------------- */
    const authProfileIds = new Set<string>();
    const auth = value.auth;
    if (!isObject(auth)) {
        fail("auth", "expected object");
    } else {
        if (!Array.isArray(auth.profiles) || auth.profiles.length === 0) {
            fail("auth.profiles", "expected a non-empty array");
        } else {
            auth.profiles.forEach((profile, index) => {
                const label = `auth.profiles[${index}]`;
                if (!isObject(profile)) {
                    fail(label, "expected object");
                    return;
                }
                if (!isNonEmptyString(profile.id)) fail(`${label}.id`, "expected string");
                else if (authProfileIds.has(profile.id)) fail(`${label}.id`, `duplicate auth profile '${profile.id}'`);
                else authProfileIds.add(profile.id);
                if (!isNonEmptyString(profile.type)) fail(`${label}.type`, "expected string");
                if (!isNonEmptyString(profile.apply)) fail(`${label}.apply`, "expected string");
                if (typeof profile.required !== "boolean") fail(`${label}.required`, "expected boolean");
                if (!isNonEmptyString(profile.credentialRef)) fail(`${label}.credentialRef`, "expected string");
                if (!isNonEmptyString(profile.description)) fail(`${label}.description`, "expected string");
                if (!Array.isArray(profile.credentialFields) || profile.credentialFields.length === 0) {
                    fail(`${label}.credentialFields`, "expected non-empty array");
                }
                if (!Array.isArray(profile.headers)) fail(`${label}.headers`, "expected array");
                if (!isObject(profile.rotation)) fail(`${label}.rotation`, "expected object");
                if (profile.type === "TOKEN_ENDPOINT" && !isObject(profile.tokenEndpoint)) {
                    fail(`${label}.tokenEndpoint`, "TOKEN_ENDPOINT profiles require tokenEndpoint details");
                }
                if (
                    (profile.type === "REQUEST_SIGNATURE" || isObject(profile.signature)) &&
                    profile.type === "REQUEST_SIGNATURE" &&
                    !isObject(profile.signature)
                ) {
                    fail(`${label}.signature`, "REQUEST_SIGNATURE profiles require signature details");
                }
            });
        }
        if (!isObject(auth.inboundVerification)) {
            fail("auth.inboundVerification", "expected object");
        }
        if (!isObject(auth.rotation)) fail("auth.rotation", "expected object");
    }

    /* operations ---------------------------------------------------------------------------- */
    const operationIds = new Set<string>();
    const operationEndpointRefs = new Map<string, string[]>();
    if (!Array.isArray(value.operations)) {
        fail("operations", "expected array");
    } else {
        for (const required of REQUIRED_OPERATIONS) {
            if (!value.operations.some((entry) => isObject(entry) && entry.id === required)) {
                fail("operations", `missing required operation '${required}'`);
            }
        }
        value.operations.forEach((operation, index) => {
            const label = `operations[${index}]`;
            if (!isObject(operation)) {
                fail(label, "expected object");
                return;
            }
            if (!isNonEmptyString(operation.id)) fail(`${label}.id`, "expected string");
            else if (operationIds.has(operation.id)) fail(`${label}.id`, `duplicate operation '${operation.id}'`);
            else operationIds.add(operation.id);
            if (isNonEmptyString(operation.id) && !OPERATION_IDS.has(operation.id)) {
                fail(`${label}.id`, `unknown operation '${operation.id}' (not in §14.2 catalogue)`);
            }
            if (!isNonEmptyString(operation.name)) fail(`${label}.name`, "expected string");
            if (!isNonEmptyString(operation.phase) || !PHASE_IDS.has(operation.phase)) {
                fail(`${label}.phase`, `invalid flow phase ${JSON.stringify(operation.phase)}`);
            }
            if (typeof operation.supported !== "boolean") fail(`${label}.supported`, "expected boolean");
            if (!isNonEmptyString(operation.mode)) fail(`${label}.mode`, "expected string");
            if (!isNonEmptyString(operation.description)) fail(`${label}.description`, "expected string");
            if (!isNonEmptyStringArray(operation.endpointIds)) {
                fail(`${label}.endpointIds`, "expected non-empty endpoint id list");
            } else {
                operationEndpointRefs.set(operation.id, operation.endpointIds);
            }
        });
    }

    /* endpoints ----------------------------------------------------------------------------- */
    const endpointIds = new Set<string>();
    const routeKeys = new Set<string>();
    const endpointsById = new Map<string, Record<string, unknown>>();
    if (!Array.isArray(value.endpoints) || value.endpoints.length === 0) {
        fail("endpoints", "expected a non-empty array");
    } else {
        value.endpoints.forEach((endpoint, index) => {
            const label = `endpoints[${index}]`;
            if (!isObject(endpoint)) {
                fail(label, "expected object");
                return;
            }
            if (!isNonEmptyString(endpoint.id)) fail(`${label}.id`, "expected string");
            else if (endpointIds.has(endpoint.id)) fail(`${label}.id`, `duplicate endpoint id '${endpoint.id}'`);
            else {
                endpointIds.add(endpoint.id);
                endpointsById.set(endpoint.id, endpoint);
            }
            if (!isNonEmptyString(endpoint.operation) || !OPERATION_IDS.has(endpoint.operation)) {
                fail(`${label}.operation`, `unknown operation ${JSON.stringify(endpoint.operation)}`);
            }
            if (endpoint.relatedOperations !== undefined) {
                if (!isStringArray(endpoint.relatedOperations)) {
                    fail(`${label}.relatedOperations`, "expected string array");
                } else {
                    for (const related of endpoint.relatedOperations) {
                        if (!OPERATION_IDS.has(related)) {
                            fail(`${label}.relatedOperations`, `unknown related operation '${related}'`);
                        }
                    }
                }
            }
            if (!isNonEmptyString(endpoint.phase) || !PHASE_IDS.has(endpoint.phase)) {
                fail(`${label}.phase`, `invalid phase ${JSON.stringify(endpoint.phase)}`);
            }
            if (!isNonEmptyString(endpoint.method) || !HTTP_METHODS.has(endpoint.method.toUpperCase())) {
                fail(`${label}.method`, `invalid HTTP method ${JSON.stringify(endpoint.method)}`);
            } else if (endpoint.method !== endpoint.method.toUpperCase()) {
                fail(`${label}.method`, "must be uppercase");
            }
            if (!isNonEmptyString(endpoint.path) || !endpoint.path.startsWith("/")) {
                fail(`${label}.path`, "expected an absolute path starting with '/'");
            } else {
                const opens = (endpoint.path.match(/\{/g) ?? []).length;
                const closes = (endpoint.path.match(/\}/g) ?? []).length;
                if (opens !== closes) fail(`${label}.path`, "unbalanced path parameter braces");
                const routeKey = `${String(endpoint.method)} ${endpoint.path}`;
                if (routeKeys.has(routeKey)) fail(`${label}.path`, `duplicate route '${routeKey}'`);
                routeKeys.add(routeKey);
            }
            if (endpoint.legacyPaths !== undefined) {
                if (!Array.isArray(endpoint.legacyPaths)) {
                    fail(`${label}.legacyPaths`, "expected array");
                } else {
                    endpoint.legacyPaths.forEach((legacy, legacyIndex) => {
                        if (!isObject(legacy) || !isNonEmptyString(legacy.method) || !isNonEmptyString(legacy.path)) {
                            fail(`${label}.legacyPaths[${legacyIndex}]`, "expected {method, path}");
                        }
                    });
                }
            }
            if (!isNonEmptyStringArray(endpoint.contentTypes)) {
                fail(`${label}.contentTypes`, "expected non-empty content type list");
            }
            if (!isNonEmptyString(endpoint.auth)) {
                fail(`${label}.auth`, "expected auth profile id or 'none'");
            } else if (endpoint.auth !== "none" && !authProfileIds.has(endpoint.auth)) {
                fail(`${label}.auth`, `unknown auth profile '${endpoint.auth}'`);
            }
            if (!isNonEmptyString(endpoint.summary)) fail(`${label}.summary`, "expected string");
            if (!isObject(endpoint.idempotency)) {
                fail(`${label}.idempotency`, "expected object");
            } else if (typeof endpoint.idempotency.supported !== "boolean") {
                fail(`${label}.idempotency.supported`, "expected boolean");
            }
            if (!isObject(endpoint.request)) {
                fail(`${label}.request`, "expected object");
            } else {
                if (endpoint.request.contentType !== null && !isNonEmptyString(endpoint.request.contentType)) {
                    fail(`${label}.request.contentType`, "expected string or null");
                }
                if (!isObject(endpoint.request.fields)) fail(`${label}.request.fields`, "expected object");
                if (!isObject(endpoint.request.example)) fail(`${label}.request.example`, "expected object");
            }
            if (!isObject(endpoint.response)) {
                fail(`${label}.response`, "expected object");
            } else {
                if (
                    typeof endpoint.response.status !== "number" ||
                    !Number.isInteger(endpoint.response.status) ||
                    endpoint.response.status < 100 ||
                    endpoint.response.status > 599
                ) {
                    fail(`${label}.response.status`, "expected HTTP status integer");
                }
                if (!isNonEmptyString(endpoint.response.contentType)) {
                    fail(`${label}.response.contentType`, "expected content type");
                }
                if (!isObject(endpoint.response.fields)) fail(`${label}.response.fields`, "expected object");
                if (endpoint.response.example === undefined) {
                    fail(`${label}.response.example`, "expected an example response");
                }
            }
            if (!isObject(endpoint.statusMap) || Object.keys(endpoint.statusMap).length === 0) {
                fail(`${label}.statusMap`, "expected a non-empty wire→canonical status map");
            } else {
                for (const [wire, canonical] of Object.entries(endpoint.statusMap)) {
                    if (!isNonEmptyString(wire) || !isNonEmptyString(canonical)) {
                        fail(`${label}.statusMap`, "expected string→string entries");
                    }
                }
            }
            if (!isObject(endpoint.errorMap) || Object.keys(endpoint.errorMap).length === 0) {
                fail(`${label}.errorMap`, "expected a non-empty error map");
            } else {
                for (const [code, mapping] of Object.entries(endpoint.errorMap)) {
                    if (!isNonEmptyString(code) || !isObject(mapping)) {
                        fail(`${label}.errorMap.${code}`, "expected error mapping object");
                        continue;
                    }
                    if (typeof mapping.httpStatus !== "number") {
                        fail(`${label}.errorMap.${code}.httpStatus`, "expected numeric status");
                    }
                    if (typeof mapping.retryable !== "boolean") {
                        fail(`${label}.errorMap.${code}.retryable`, "expected boolean");
                    }
                }
            }
        });
    }

    // Endpoint references from the operations table.
    for (const [operationId, refs] of operationEndpointRefs) {
        for (const endpointId of refs) {
            if (!endpointIds.has(endpointId)) {
                fail("operations", `operation '${operationId}' references unknown endpoint '${endpointId}'`);
            }
        }
        const matching = [...endpointsById.values()].filter(
            (endpoint) =>
                endpoint.operation === operationId ||
                (Array.isArray(endpoint.relatedOperations) &&
                    (endpoint.relatedOperations as unknown[]).includes(operationId)),
        );
        if (matching.length === 0) {
            fail("operations", `operation '${operationId}' has no endpoint`);
        }
        const expected = new Set(matching.map((endpoint) => endpoint.id as string));
        for (const ref of refs) {
            if (endpointIds.has(ref) && !expected.has(ref)) {
                fail(
                    "operations",
                    `operation '${operationId}' references endpoint '${ref}' which is not mapped to it`,
                );
            }
        }
    }
    for (const endpoint of endpointsById.values()) {
        for (const op of [endpoint.operation, ...((endpoint.relatedOperations as string[] | undefined) ?? [])]) {
            if (!operationEndpointRefs.get(op as string)?.includes(endpoint.id as string)) {
                fail(
                    "endpoints",
                    `endpoint '${endpoint.id}' maps to operation '${op}' whose endpointIds does not include it`,
                );
            }
        }
    }

    /* amount / currency --------------------------------------------------------------------- */
    const amount = value.amount;
    if (!isObject(amount)) {
        fail("amount", "expected object");
    } else {
        const currency = amount.currencyProfile;
        if (!isObject(currency)) {
            fail("amount.currencyProfile", "expected object");
        } else {
            if (!isNonEmptyString(currency.defaultCurrency)) fail("amount.currencyProfile.defaultCurrency", "expected string");
            if (!isNonEmptyStringArray(currency.supportedCurrencies)) {
                fail("amount.currencyProfile.supportedCurrencies", "expected non-empty string array");
            }
            if (typeof currency.amountScale !== "number" || currency.amountScale <= 0) {
                fail("amount.currencyProfile.amountScale", "expected positive number");
            }
            if (typeof currency.amountPrecision !== "number" || currency.amountPrecision < 0) {
                fail("amount.currencyProfile.amountPrecision", "expected non-negative number");
            }
            for (const key of ["rounding", "wireFormat", "minAmount", "maxAmount"]) {
                if (!isNonEmptyString(currency[key])) fail(`amount.currencyProfile.${key}`, "expected string");
            }
        }
        if (!isObject(amount.referenceFormat)) {
            fail("amount.referenceFormat", "expected object");
        } else {
            for (const key of ["prefix", "template", "pattern"]) {
                if (!isNonEmptyString(amount.referenceFormat[key])) {
                    fail(`amount.referenceFormat.${key}`, "expected string");
                }
            }
        }
    }

    /* lifecycle ----------------------------------------------------------------------------- */
    const lifecycle = value.lifecycle;
    const lifecycleStates = new Set<string>();
    if (!isObject(lifecycle)) {
        fail("lifecycle", "expected object");
    } else {
        if (!isNonEmptyStringArray(lifecycle.states)) fail("lifecycle.states", "expected non-empty string array");
        else lifecycle.states.forEach((state) => lifecycleStates.add(state));
        if (!isNonEmptyString(lifecycle.initialState) || !lifecycleStates.has(lifecycle.initialState)) {
            fail("lifecycle.initialState", "must be one of lifecycle.states");
        }
        if (!isNonEmptyStringArray(lifecycle.terminalStates)) {
            fail("lifecycle.terminalStates", "expected non-empty string array");
        } else {
            for (const state of lifecycle.terminalStates) {
                if (!lifecycleStates.has(state)) fail("lifecycle.terminalStates", `unknown state '${state}'`);
            }
        }
        if (!Array.isArray(lifecycle.transitions) || lifecycle.transitions.length === 0) {
            fail("lifecycle.transitions", "expected non-empty array");
        } else {
            lifecycle.transitions.forEach((transition, index) => {
                const label = `lifecycle.transitions[${index}]`;
                if (!isObject(transition)) {
                    fail(label, "expected object");
                    return;
                }
                for (const key of ["from", "to", "trigger"]) {
                    if (!isNonEmptyString(transition[key])) fail(`${label}.${key}`, "expected string");
                }
                if (isNonEmptyString(transition.from) && !lifecycleStates.has(transition.from)) {
                    fail(`${label}.from`, `unknown state '${transition.from}'`);
                }
                if (isNonEmptyString(transition.to) && !lifecycleStates.has(transition.to)) {
                    fail(`${label}.to`, `unknown state '${transition.to}'`);
                }
            });
        }
        if (!isObject(lifecycle.wireStatuses) || Object.keys(lifecycle.wireStatuses).length === 0) {
            fail("lifecycle.wireStatuses", "expected non-empty wire→canonical state map");
        } else {
            for (const [wire, canonical] of Object.entries(lifecycle.wireStatuses)) {
                if (!isNonEmptyString(wire) || !isNonEmptyString(canonical)) {
                    fail("lifecycle.wireStatuses", "expected string→string entries");
                } else if (!lifecycleStates.has(canonical)) {
                    fail(`lifecycle.wireStatuses.${wire}`, `unknown lifecycle state '${canonical}'`);
                }
            }
        }
        if (!Array.isArray(lifecycle.statusMappings) || lifecycle.statusMappings.length === 0) {
            fail("lifecycle.statusMappings", "expected non-empty array");
        }
        if (!isObject(lifecycle.holds)) fail("lifecycle.holds", "expected object");
        if (!isObject(lifecycle.refunds)) fail("lifecycle.refunds", "expected object");
    }

    /* webhooks ------------------------------------------------------------------------------ */
    const webhooks = value.webhooks;
    if (!isObject(webhooks)) {
        fail("webhooks", "expected object");
    } else {
        if (!isObject(webhooks.envelope)) {
            fail("webhooks.envelope", "expected object");
        } else {
            if (!isNonEmptyString(webhooks.envelope.contentType)) fail("webhooks.envelope.contentType", "expected string");
            if (!isNonEmptyString(webhooks.envelope.eventField)) fail("webhooks.envelope.eventField", "expected string");
            if (!isNonEmptyStringArray(webhooks.envelope.correlationFields)) {
                fail("webhooks.envelope.correlationFields", "expected non-empty string array");
            }
            if (!isObject(webhooks.envelope.example)) fail("webhooks.envelope.example", "expected object");
        }
        if (!isObject(webhooks.signing)) {
            fail("webhooks.signing", "expected object");
        } else {
            for (const key of [
                "algorithm",
                "canonicalizationMode",
                "outputEncoding",
                "secretEncoding",
                "signatureHeader",
            ]) {
                if (!isNonEmptyString(webhooks.signing[key])) {
                    fail(`webhooks.signing.${key}`, "expected non-empty string");
                }
            }
        }
        if (!isObject(webhooks.correlation)) {
            fail("webhooks.correlation", "expected object");
        } else {
            for (const key of ["referenceField", "providerReferenceField"]) {
                if (!isNonEmptyString(webhooks.correlation[key])) {
                    fail(`webhooks.correlation.${key}`, "expected string");
                }
            }
        }
        if (!Array.isArray(webhooks.events) || webhooks.events.length === 0) {
            fail("webhooks.events", "expected non-empty event catalogue");
        } else {
            webhooks.events.forEach((event, index) => {
                const label = `webhooks.events[${index}]`;
                if (!isObject(event)) {
                    fail(label, "expected object");
                    return;
                }
                for (const key of ["name", "description", "canonicalStatus"]) {
                    if (!isNonEmptyString(event[key])) fail(`${label}.${key}`, "expected string");
                }
            });
        }
        if (!isObject(webhooks.retry) || typeof webhooks.retry.maxAttempts !== "number") {
            fail("webhooks.retry", "expected object with numeric maxAttempts");
        }
        if (!isObject(webhooks.acknowledgement) || typeof webhooks.acknowledgement.status !== "number") {
            fail("webhooks.acknowledgement", "expected object with numeric status");
        }
    }

    /* hosted / SDK -------------------------------------------------------------------------- */
    const hosted = value.hosted;
    if (!isObject(hosted)) {
        fail("hosted", "expected object");
    } else {
        for (const key of [
            "hostedCheckout",
            "redirect",
            "embedded",
            "qr",
            "deepLink",
            "pushApproval",
            "payCode",
            "sdk",
        ]) {
            const entry = hosted[key];
            if (!isObject(entry)) {
                fail(`hosted.${key}`, "expected object");
            } else if (key !== "hostedCheckout" && typeof entry.supported !== "boolean") {
                fail(`hosted.${key}.supported`, "expected boolean");
            }
        }
    }

    /* testing ------------------------------------------------------------------------------- */
    const testing = value.testing;
    if (!isObject(testing)) {
        fail("testing", "expected object");
    } else {
        if (!Array.isArray(testing.accounts) || testing.accounts.length === 0) {
            fail("testing.accounts", "expected non-empty test account personas");
        } else {
            testing.accounts.forEach((account, index) => {
                if (!isObject(account)) fail(`testing.accounts[${index}]`, "expected object");
                else {
                    for (const key of ["holderName", "identifier", "status", "availableBalanceLyd"]) {
                        if (!isNonEmptyString(account[key])) {
                            fail(`testing.accounts[${index}].${key}`, "expected string");
                        }
                    }
                }
            });
        }
        if (!isObject(testing.accountConventions)) fail("testing.accountConventions", "expected object");
        if (!Array.isArray(testing.scenarios) || testing.scenarios.length === 0) {
            fail("testing.scenarios", "expected non-empty scenario list");
        }
        if (!Array.isArray(testing.magicInputs) || testing.magicInputs.length === 0) {
            fail("testing.magicInputs", "expected non-empty magic input list");
        }
        if (!Array.isArray(testing.chaosModes) || testing.chaosModes.length === 0) {
            fail("testing.chaosModes", "expected non-empty chaos mode list");
        }
    }

    /* examples ------------------------------------------------------------------------------ */
    if (!Array.isArray(value.examples) || value.examples.length < 3) {
        fail("examples", "expected at least three request/response examples");
    } else {
        value.examples.forEach((example, index) => {
            const label = `examples[${index}]`;
            if (!isObject(example)) {
                fail(label, "expected object");
                return;
            }
            if (!isNonEmptyString(example.name)) fail(`${label}.name`, "expected string");
            if (example.kind === "webhook") {
                if (!isNonEmptyString(example.event)) fail(`${label}.event`, "webhook example requires event name");
                if (!isObject(example.request) || !isObject(example.response)) {
                    fail(label, "expected request and response examples");
                }
                return;
            }
            if (!isNonEmptyString(example.endpointId)) {
                fail(`${label}.endpointId`, "expected endpoint id");
                return;
            }
            const endpoint = endpointsById.get(example.endpointId);
            if (!endpoint) {
                fail(`${label}.endpointId`, `unknown endpoint '${example.endpointId}'`);
                return;
            }
            if (!isObject(example.request) || !isObject(example.response)) {
                fail(label, "expected request and response objects");
                return;
            }
            if (String(example.request.method ?? "").toUpperCase() !== String(endpoint.method)) {
                fail(`${label}.request.method`, `expected ${String(endpoint.method)}`);
            }
            const expectedResponse = endpoint.response as Record<string, unknown>;
            const exampleResponse = example.response as Record<string, unknown>;
            if (exampleResponse.status !== expectedResponse.status) {
                fail(`${label}.response.status`, `expected ${String(expectedResponse.status)}`);
            }
        });
    }

    /* reconciliation ------------------------------------------------------------------------ */
    const reconciliation = value.reconciliation;
    if (!isObject(reconciliation)) {
        fail("reconciliation", "expected object");
    } else {
        const statement = reconciliation.statement;
        if (!isObject(statement)) {
            fail("reconciliation.statement", "expected object");
        } else {
            if (!isNonEmptyString(statement.endpointId)) fail("reconciliation.statement.endpointId", "expected string");
            else if (!endpointIds.has(statement.endpointId)) {
                fail("reconciliation.statement.endpointId", `unknown endpoint '${statement.endpointId}'`);
            }
            if (!isNonEmptyStringArray(statement.formats)) fail("reconciliation.statement.formats", "expected formats");
            if (!isNonEmptyStringArray(statement.csvColumns)) {
                fail("reconciliation.statement.csvColumns", "expected non-empty CSV column list");
            }
            if (!isNonEmptyStringArray(statement.settledStatuses)) {
                fail("reconciliation.statement.settledStatuses", "expected non-empty status list");
            }
        }
        if (!isObject(reconciliation.clearing)) fail("reconciliation.clearing", "expected object");
    }

    /* errors -------------------------------------------------------------------------------- */
    const errors = value.errors;
    if (!isObject(errors)) {
        fail("errors", "expected object");
    } else {
        if (!isObject(errors.envelope)) fail("errors.envelope", "expected object");
        const codes = new Set<string>();
        if (!Array.isArray(errors.catalog) || errors.catalog.length === 0) {
            fail("errors.catalog", "expected non-empty error catalogue");
        } else {
            errors.catalog.forEach((entry, index) => {
                const label = `errors.catalog[${index}]`;
                if (!isObject(entry)) {
                    fail(label, "expected object");
                    return;
                }
                if (!isNonEmptyString(entry.code)) fail(`${label}.code`, "expected string");
                else if (codes.has(entry.code)) fail(`${label}.code`, `duplicate error code '${entry.code}'`);
                else codes.add(entry.code);
                if (typeof entry.httpStatus !== "number") fail(`${label}.httpStatus`, "expected number");
                if (typeof entry.retryable !== "boolean") fail(`${label}.retryable`, "expected boolean");
                if (!isNonEmptyString(entry.description)) fail(`${label}.description`, "expected string");
            });
        }
    }

    /* changelog ----------------------------------------------------------------------------- */
    if (!Array.isArray(value.changelog) || value.changelog.length === 0) {
        fail("changelog", "expected non-empty changelog");
    } else {
        value.changelog.forEach((entry, index) => {
            const label = `changelog[${index}]`;
            if (!isObject(entry)) {
                fail(label, "expected object");
                return;
            }
            if (!isNonEmptyString(entry.version)) fail(`${label}.version`, "expected string");
            if (!isNonEmptyString(entry.date)) fail(`${label}.date`, "expected string");
            if (!isNonEmptyStringArray(entry.changes)) fail(`${label}.changes`, "expected non-empty change list");
            if (typeof entry.breaking !== "boolean") fail(`${label}.breaking`, "expected boolean");
        });
    }

    return issues;
}

/** Validates the manifest set against the runtime descriptor and blueprint catalogues. */
export function validateManifestSet(
    manifests: ManifestFile[],
    descriptors: RuntimeDescriptor[],
    blueprints: BlueprintGatewayCoverage[],
): string[] {
    const issues: string[] = [];
    if (manifests.length === 0) return ["provider-contracts: no manifests found"];

    const byCode = new Map<string, ManifestFile>();
    for (const entry of manifests) {
        if (byCode.has(entry.code)) {
            issues.push(`provider-contracts/${entry.code}: duplicate provider code`);
            continue;
        }
        byCode.set(entry.code, entry);
        if (entry.manifest.contractVersion !== entry.contractVersion) {
            issues.push(
                `provider-contracts/${entry.code}/${entry.contractVersion}: contractVersion '${entry.manifest.contractVersion}' does not match directory`,
            );
        }
    }

    // Runtime descriptor coverage: one manifest per descriptor family.
    const matchedManifests = new Set<string>();
    for (const descriptor of descriptors) {
        const matches = manifests.filter((entry) => providerCodeMatches(entry.manifest, descriptor));
        if (matches.length === 0) {
            issues.push(
                `coverage: runtime descriptor gateway=${descriptor.gatewayCode} rail=${descriptor.railCode} has no provider manifest`,
            );
            continue;
        }
        if (matches.length > 1) {
            issues.push(
                `coverage: runtime descriptor gateway=${descriptor.gatewayCode} matches multiple manifests (${matches
                    .map((entry) => entry.code)
                    .join(", ")})`,
            );
        }
        const entry = matches[0];
        matchedManifests.add(entry.code);
        const provider = entry.manifest.provider;
        if (!provider.gatewayCodes.includes(descriptor.gatewayCode)) {
            issues.push(
                `provider-contracts/${entry.code}: provider.gatewayCodes must include '${descriptor.gatewayCode}'`,
            );
        }
        if (provider.railCode !== descriptor.railCode) {
            issues.push(
                `provider-contracts/${entry.code}: provider.railCode '${provider.railCode}' must equal descriptor rail '${descriptor.railCode}'`,
            );
        }
        for (const alias of descriptor.aliases) {
            if (!provider.aliases.includes(alias)) {
                issues.push(
                    `provider-contracts/${entry.code}: provider.aliases is missing descriptor alias '${alias}'`,
                );
            }
        }
        for (const mode of descriptor.collectionModes) {
            if (!entry.manifest.capabilities.collectionModes.includes(mode)) {
                issues.push(
                    `provider-contracts/${entry.code}: capabilities.collectionModes is missing descriptor mode '${mode}'`,
                );
            }
        }
        if (!provider.aliases.includes(descriptor.gatewayCode)) {
            issues.push(
                `provider-contracts/${entry.code}: provider.aliases must include gateway code '${descriptor.gatewayCode}'`,
            );
        }
        if (provider.descriptor.otpLength !== descriptor.otpLength) {
            issues.push(
                `provider-contracts/${entry.code}: provider.descriptor.otpLength must equal ${descriptor.otpLength}`,
            );
        }
        if (provider.descriptor.defaultOtp !== descriptor.defaultOtp) {
            issues.push(
                `provider-contracts/${entry.code}: provider.descriptor.defaultOtp must equal '${descriptor.defaultOtp}'`,
            );
        }
    }
    for (const entry of manifests) {
        if (!matchedManifests.has(entry.code)) {
            issues.push(
                `provider-contracts/${entry.code}: manifest does not map to any runtime descriptor family`,
            );
        }
    }

    // Production blueprint coverage.
    for (const blueprint of blueprints) {
        const entry = manifests.find((candidate) =>
            candidate.manifest.provider.gatewayCodes.includes(blueprint.gatewayCode),
        );
        if (!entry) {
            issues.push(
                `coverage: blueprint '${blueprint.blueprintKey}' gateway '${blueprint.gatewayCode}' has no provider manifest`,
            );
            continue;
        }
        const { provider, capabilities } = entry.manifest;
        if (!provider.blueprintKeys.includes(blueprint.blueprintKey)) {
            issues.push(
                `provider-contracts/${entry.code}: provider.blueprintKeys is missing '${blueprint.blueprintKey}'`,
            );
        }
        if (
            blueprint.blueprintRailCode &&
            provider.blueprintRailCode !== blueprint.blueprintRailCode
        ) {
            issues.push(
                `provider-contracts/${entry.code}: provider.blueprintRailCode '${provider.blueprintRailCode}' must equal blueprint rail '${blueprint.blueprintRailCode}'`,
            );
        }
        if (provider.kind !== blueprint.kind) {
            issues.push(
                `provider-contracts/${entry.code}: provider.kind '${provider.kind}' must equal blueprint kind '${blueprint.kind}'`,
            );
        }
        if (blueprint.operator && provider.operator !== blueprint.operator) {
            issues.push(
                `provider-contracts/${entry.code}: provider.operator '${provider.operator}' must equal blueprint operator '${blueprint.operator}'`,
            );
        }
        for (const mode of [...blueprint.railModes, ...blueprint.railSubModes]) {
            if (!capabilities.collectionModes.includes(mode)) {
                issues.push(
                    `provider-contracts/${entry.code}: capabilities.collectionModes is missing blueprint mode '${mode}'`,
                );
            }
        }
    }

    return issues;
}
