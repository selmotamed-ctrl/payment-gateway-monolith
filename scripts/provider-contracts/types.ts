#!/usr/bin/env bun
/**
 * Shared types and constants for the provider contract manifest tooling.
 *
 * The manifests under `provider-contracts/<provider>/v1/manifest.json` are the source of truth.
 * This tooling validates them and renders the provider manuals + OpenAPI/AsyncAPI documents under
 * `docs/providers/`. Do not hand-edit generated files.
 */

export const MANIFEST_SCHEMA_VERSION = "1.0";
export const DEFAULT_CONTRACT_VERSION = "v1";

export const REQUIRED_OPERATIONS = [
    "credential_check",
    "pre_initiate",
    "initiate",
    "submit",
    "verify",
    "cancel",
    "void",
    "capture",
    "refund_full",
    "refund_partial",
    "reversal",
    "settlement",
] as const;
export type RequiredOperation = (typeof REQUIRED_OPERATIONS)[number];

export const FLOW_PHASES = [
    "CREDENTIAL_CHECK",
    "PRE_INITIATE",
    "INITIATE",
    "SUBMIT",
    "VERIFY",
    "CANCEL",
    "REFUND",
    "VOID",
    "CAPTURE",
    "SETTLEMENT_FETCH",
] as const;
export type FlowPhase = (typeof FLOW_PHASES)[number];

export const COLLECTION_MODES = [
    "OTP_PULL",
    "REDIRECT",
    "EMBEDDED",
    "PUSH_APPROVAL",
    "QR_DISPLAY",
    "PAY_CODE",
    "DEEP_LINK",
    "HYBRID",
    "MANUAL",
] as const;
export type CollectionMode = (typeof COLLECTION_MODES)[number];

export interface DisplayName {
    en: string;
    ar: string;
}

export interface FieldSpec {
    type: string;
    required?: boolean;
    description?: string;
    enum?: string[];
    format?: string;
    default?: unknown;
    sensitive?: boolean;
    [key: string]: unknown;
}

export interface LegacyPath {
    method: string;
    path: string;
}

export interface RequestSpec {
    contentType: string | null;
    fields: Record<string, FieldSpec>;
    requiredFields?: string[];
    pathParameters?: Array<Record<string, unknown>>;
    queryParameters?: Array<Record<string, unknown>>;
    example: Record<string, unknown>;
}

export interface ResponseSpec {
    status: number;
    contentType: string;
    fields: Record<string, FieldSpec>;
    example: unknown;
}

export interface EndpointSpec {
    id: string;
    operation: string;
    relatedOperations?: string[];
    phase: FlowPhase;
    method: string;
    path: string;
    legacyPaths?: LegacyPath[];
    contentTypes: string[];
    auth: string;
    summary: string;
    description?: string;
    subMode?: string;
    idempotency: Record<string, unknown>;
    request: RequestSpec;
    response: ResponseSpec;
    statusMap: Record<string, string>;
    errorMap: Record<string, Record<string, unknown>>;
    [key: string]: unknown;
}

export interface AuthProfile {
    id: string;
    type: string;
    apply: string;
    required: boolean;
    credentialRef: string;
    credentialFields: Array<Record<string, unknown>>;
    headers: Array<Record<string, unknown>>;
    description: string;
    tokenEndpoint: Record<string, unknown> | null;
    signature: Record<string, unknown> | null;
    mtls: Record<string, unknown> | null;
    rotation: Record<string, unknown>;
    [key: string]: unknown;
}

export interface OperationSpec {
    id: string;
    name: string;
    phase: FlowPhase;
    supported: boolean;
    mode: string;
    endpointIds: string[];
    description: string;
    [key: string]: unknown;
}

export interface ProviderManifest {
    schemaVersion: string;
    contractVersion: string;
    provider: {
        code: string;
        family: string;
        gatewayCodes: string[];
        railCode: string;
        aliases: string[];
        displayName: DisplayName;
        operator: string;
        country: string;
        kind: string;
        status: string;
        description: string;
        blueprintKeys: string[];
        blueprintRailCode: string | null;
        basePath: string;
        providerBasePath: string;
        descriptor: {
            name: string;
            defaultOtp: string;
            otpLength: number;
            collectionModes: string[];
            aliases: string[];
        };
        [key: string]: unknown;
    };
    capabilities: {
        collectionModes: string[];
        collectionModeDetails: Array<{
            mode: string;
            description: string;
            customerAction: string;
        }>;
        operations: Record<string, boolean>;
        features: Record<string, boolean>;
    };
    operations: OperationSpec[];
    auth: {
        profiles: AuthProfile[];
        inboundVerification: Record<string, unknown>;
        rotation: Record<string, unknown>;
    };
    amount: {
        currencyProfile: Record<string, unknown>;
        referenceFormat: Record<string, unknown>;
    };
    lifecycle: {
        states: string[];
        initialState: string;
        terminalStates: string[];
        transitions: Array<Record<string, unknown>>;
        wireStatuses: Record<string, string>;
        statusMappings: Array<Record<string, unknown>>;
        holds: Record<string, unknown>;
        refunds: Record<string, unknown>;
    };
    endpoints: EndpointSpec[];
    webhooks: {
        envelope: Record<string, unknown>;
        signing: Record<string, unknown>;
        correlation: Record<string, unknown>;
        events: Array<Record<string, unknown>>;
        retry: Record<string, unknown>;
        acknowledgement: Record<string, unknown>;
        channels?: Array<Record<string, unknown>>;
    };
    hosted: {
        hostedCheckout: Record<string, unknown>;
        redirect: Record<string, unknown>;
        embedded: Record<string, unknown>;
        qr: Record<string, unknown>;
        deepLink: Record<string, unknown>;
        pushApproval: Record<string, unknown>;
        payCode: Record<string, unknown>;
        sdk: Record<string, unknown>;
    };
    testing: {
        accounts: Array<Record<string, unknown>>;
        accountConventions: Record<string, unknown>;
        scenarios: Array<Record<string, unknown>>;
        magicInputs: Array<Record<string, unknown>>;
        chaosModes: Array<Record<string, unknown>>;
    };
    examples: Array<Record<string, unknown>>;
    reconciliation: {
        statement: Record<string, unknown>;
        clearing: Record<string, unknown>;
    };
    errors: {
        envelope: Record<string, unknown>;
        catalog: Array<Record<string, unknown>>;
    };
    changelog: Array<Record<string, unknown>>;
    [key: string]: unknown;
}

export interface RuntimeDescriptor {
    railCode: string;
    gatewayCode: string;
    name: string;
    collectionModes: string[];
    aliases: string[];
    defaultOtp: string;
    otpLength: number;
}

export interface BlueprintGatewayCoverage {
    blueprintKey: string;
    gatewayCode: string;
    gatewayName: string;
    operator: string;
    kind: string;
    blueprintRailCode: string | null;
    railModes: string[];
    railSubModes: string[];
}

export interface ManifestFile {
    code: string;
    contractVersion: string;
    relativePath: string;
    manifest: ProviderManifest;
}
