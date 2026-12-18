/**
 * Generates `backend-rs/bins/fake-rails-rs/src/contracts_data.rs` from the validated provider
 * manifests. The generated Rust tables are embedded into the standalone Fake Rails binary, so the
 * runtime has no filesystem dependency on `provider-contracts/` while still being manifest-driven.
 */
import type { AuthProfile, EndpointSpec, FieldSpec, ProviderManifest } from "./types";

const q = (value: unknown): string => {
    if (typeof value !== "string") throw new Error(`expected string for Rust literal, got ${typeof value}`);
    return JSON.stringify(value);
};

const opt = (value: unknown): string =>
    value === null || value === undefined ? "None" : `Some(${q(value)})`;

const bool = (value: unknown): string => (value === true ? "true" : "false");

const strSlice = (values: unknown): string => {
    if (!Array.isArray(values)) return "&[]";
    return `&[${values.map((entry) => q(entry)).join(", ")}]`;
};

const pathTupleSlice = (values: unknown): string => {
    if (!Array.isArray(values)) return "&[]";
    return `&[${values
        .map((entry) => `(${q((entry as any).method)}, ${q((entry as any).path)})`)
        .join(", ")}]`;
};

const fieldSpec = (name: string, spec: FieldSpec): string => {
    const enumValues = Array.isArray(spec.enum) ? spec.enum : [];
    const defaultText =
        spec.default === undefined || spec.default === null
            ? null
            : typeof spec.default === "string"
              ? spec.default
              : JSON.stringify(spec.default);
    return `FieldSpec { name: ${q(name)}, ty: ${q(spec.type ?? "string")}, required: ${bool(spec.required)}, format: ${opt(spec.format)}, pattern: ${opt(spec.pattern)}, enum_values: ${strSlice(enumValues)}, default_value: ${opt(defaultText)} }`;
};

const fieldsSlice = (fields: Record<string, FieldSpec> | undefined): string => {
    if (!fields) return "&[]";
    const entries = Object.entries(fields).map(([name, spec]) => fieldSpec(name, spec));
    return `&[\n        ${entries.join(",\n        ")}\n    ]`;
};

const queryParams = (params: unknown): string => {
    if (!Array.isArray(params)) return "&[]";
    return `&[${params
        .map((entry) => {
            const enumValues = Array.isArray((entry as any).enum) ? (entry as any).enum : [];
            return `ParamSpec { name: ${q((entry as any).name)}, enum_values: ${strSlice(enumValues)} }`;
        })
        .join(", ")}]`;
};

const pathParams = (params: unknown): string => {
    if (!Array.isArray(params)) return "&[]";
    return `&[${params.map((entry) => q((entry as any).name)).join(", ")}]`;
};

const responseFields = (fields: Record<string, FieldSpec> | undefined): string => {
    if (!fields) return "&[]";
    return `&[${Object.entries(fields)
        .map(([name, spec]) => `(${q(name)}, ${q(spec.type ?? "string")})`)
        .join(", ")}]`;
};

const tokenEndpoint = (endpoint: any): string => {
    if (!endpoint) return "None";
    return `Some(TokenEndpointSpec { path: ${q(endpoint.path)}, request_path: ${q(endpoint.requestPath ?? endpoint.path)}, legacy_paths: ${pathTupleSlice(endpoint.legacyPaths)}, method: ${q(endpoint.method ?? "POST")}, content_type: ${q(endpoint.contentType ?? "application/x-www-form-urlencoded")}, grant_type: ${q(endpoint.grantType ?? "client_credentials")}, request_fields: ${strSlice(endpoint.requestFields)}, access_token_selector: ${q(endpoint.accessTokenSelector ?? "access_token")}, expires_in_selector: ${q(endpoint.expiresInSelector ?? "expires_in")}, default_expires_in_seconds: ${Number(endpoint.defaultExpiresInSeconds ?? 3600)}, header_name: ${q(endpoint.headerName ?? "Authorization")}, header_scheme: ${q(endpoint.headerScheme ?? "Bearer")} })`;
};

const signature = (sig: any): string => {
    if (!sig) return "None";
    return `Some(SignatureSpec { algorithm: ${q(sig.algorithm)}, canonicalization_mode: ${q(sig.canonicalizationMode)}, output_encoding: ${q(sig.outputEncoding)}, secret_encoding: ${q(sig.secretEncoding)}, signature_header: ${q(sig.signatureHeader)}, timestamp_header: ${opt(sig.timestampHeader)}, timestamp_tolerance_seconds: ${Number(sig.timestampToleranceSeconds ?? 0)}, canonical_template: ${opt(sig.canonicalTemplate)}, included_fields: ${strSlice(sig.includedFields ?? [])}, excluded_fields: ${strSlice(sig.excludedFields ?? [])} })`;
};

const mtls = (entry: any): string => {
    if (!entry) return "None";
    return `Some(MtlsSpec { tls_version: ${q(entry.tlsVersion ?? "TLS1.3")}, client_certificate_field: ${q(entry.clientCertificateField ?? "client_certificate")}, private_key_field: ${q(entry.privateKeyField ?? "private_key")}, reject_unknown_ca: ${bool(entry.rejectUnknownCa ?? true)} })`;
};

const authProfile = (profile: AuthProfile & Record<string, any>): string => {
    const headers = Array.isArray(profile.headers)
        ? profile.headers
              .map(
                  (header: any) =>
                      `HeaderSpec { name: ${q(header.name)}, format: ${opt(header.format)} }`,
              )
              .join(", ")
        : "";
    const credentialFields = Array.isArray(profile.credentialFields)
        ? profile.credentialFields.map((entry: any) => entry.name).filter(Boolean)
        : [];
    return `AuthProfileSpec {
        id: ${q(profile.id)},
        kind: ${q(profile.type)},
        apply: ${q(profile.apply)},
        required: ${bool(profile.required)},
        headers: &[${headers}],
        credential_fields: ${strSlice(credentialFields)},
        token_endpoint: ${tokenEndpoint(profile.tokenEndpoint)},
        signature: ${signature(profile.signature)},
        mtls: ${mtls(profile.mtls)},
    }`;
};

const endpoint = (entry: EndpointSpec & Record<string, any>): string => {
    const request = entry.request ?? {};
    const response = entry.response ?? {};
    return `EndpointSpec {
        id: ${q(entry.id)},
        operation: ${q(entry.operation)},
        phase: ${q(entry.phase)},
        method: ${q(entry.method)},
        path: ${q(entry.path)},
        legacy_paths: ${pathTupleSlice(entry.legacyPaths)},
        content_types: ${strSlice(entry.contentTypes)},
        auth: ${q(entry.auth)},
        sub_mode: ${opt(entry.subMode)},
        related_operations: ${strSlice(entry.relatedOperations ?? [])},
        idempotency_supported: ${bool(entry.idempotency?.supported)},
        required_fields: ${strSlice(request.requiredFields ?? [])},
        fields: ${fieldsSlice(request.fields)},
        path_parameters: ${pathParams(request.pathParameters)},
        query_parameters: ${queryParams(request.queryParameters)},
        response_fields: ${responseFields(response.fields)},
    }`;
};

const defaultWebhookPathToken = (manifest: ProviderManifest): string | null => {
    const channels = (manifest.webhooks as any).channels;
    if (!Array.isArray(channels)) return null;
    const webhook = channels.find((channel: any) => channel.type === "WEBHOOK");
    if (webhook && typeof webhook.pathToken === "string" && webhook.pathToken) {
        return webhook.pathToken;
    }
    const primary = channels.find((channel: any) => typeof channel.pathToken === "string" && channel.pathToken);
    return primary ? primary.pathToken : null;
};

const provider = (manifest: ProviderManifest): string => {
    const p = manifest.provider as any;
    const amount = manifest.amount.currencyProfile;
    const signing: any = manifest.webhooks.signing;
    const retry: any = manifest.webhooks.retry;
    const ack: any = manifest.webhooks.acknowledgement;
    const statement: any = manifest.reconciliation.statement;
    const errors = manifest.errors.catalog as any[];
    const operations = manifest.operations as any[];
    const authAny = manifest.auth as any;
    const overlap = Number(authAny.rotation?.overlapSeconds ?? 0);
    return `ProviderContract {
    code: ${q(p.code)},
    rail_code: ${q(p.railCode)},
    gateway_codes: ${strSlice(p.gatewayCodes)},
    aliases: ${strSlice(p.aliases)},
    descriptor_name: ${q(p.descriptor.name)},
    descriptor_aliases: ${strSlice(p.descriptor.aliases)},
    descriptor_collection_modes: ${strSlice(p.descriptor.collectionModes)},
    default_otp: ${q(p.descriptor.defaultOtp)},
    otp_length: ${Number(p.descriptor.otpLength)},
    collection_modes: ${strSlice(manifest.capabilities.collectionModes)},
    amount: AmountProfile {
        default_currency: ${q(amount.defaultCurrency)},
        supported_currencies: ${strSlice(amount.supportedCurrencies)},
        amount_scale: ${Number(amount.amountScale)},
        amount_precision: ${Number(amount.amountPrecision)},
        rounding: ${q(amount.rounding)},
        wire_format: ${q(amount.wireFormat)},
        ledger_decimal_places: ${Number(amount.ledgerDecimalPlaces ?? 4)},
        min_amount: ${q(amount.minAmount)},
        max_amount: ${q(amount.maxAmount)},
        currency_exponent: ${Number(amount.currencyExponent ?? 1000)},
    },
    auth: AuthContract {
        profiles: &[
            ${(authAny.profiles ?? []).map(authProfile).join(",\n            ")}
        ],
        rotation_overlap_seconds: ${overlap},
    },
    endpoints: &[
        ${manifest.endpoints.map((entry) => endpoint(entry as any)).join(",\n        ")}
    ],
    webhooks: WebhookContract {
        profile_id: ${q(signing.profileId ?? signing.algorithm)},
        algorithm: ${q(signing.algorithm)},
        canonicalization_mode: ${q(signing.canonicalizationMode)},
        output_encoding: ${q(signing.outputEncoding)},
        secret_encoding: ${q(signing.secretEncoding)},
        signature_header: ${q(signing.signatureHeader)},
        timestamp_header: ${opt(signing.timestampHeader)},
        timestamp_tolerance_seconds: ${Number(signing.timestampToleranceSeconds ?? 0)},
        max_attempts: ${Number(retry.maxAttempts ?? 5)},
        backoff_seconds: ${Array.isArray(retry.backoffSeconds) ? `&[${retry.backoffSeconds.map((n: number) => Number(n)).join(", ")}]` : "&[1, 2, 4, 8, 16]"},
        timeout_ms: ${Number(ack.timeoutMs ?? 10000)},
        events: ${strSlice((manifest.webhooks.events ?? []).map((event: any) => event.name))},
        default_path_token: ${opt(defaultWebhookPathToken(manifest))},
    },
    statement: StatementContract {
        formats: ${strSlice(statement.formats)},
        page_size: ${Number(statement.pagination?.pageSize ?? 1000)},
        cursor_param: ${q(statement.pagination?.cursorParam ?? "cursor")},
        settled_statuses: ${strSlice(statement.settledStatuses)},
        csv_columns: ${strSlice(statement.csvColumns)},
    },
    errors: &[
        ${errors
            .map(
                (entry) =>
                    `ErrorSpec { code: ${q(entry.code)}, http_status: ${Number(entry.httpStatus)}, retryable: ${bool(entry.retryable)} }`,
            )
            .join(",\n        ")}
    ],
    operations: &[
        ${operations
            .map(
                (entry) =>
                    `OperationSpec { id: ${q(entry.id)}, supported: ${bool(entry.supported)}, mode: ${q(entry.mode)}, endpoint_ids: ${strSlice(entry.endpointIds)} }`,
            )
            .join(",\n        ")}
    ],
}`;
};

/** Renders the complete generated Rust module for the validated manifests. */
export function renderRuntimeContracts(manifests: ProviderManifest[]): string {
    const sorted = [...manifests].sort((left, right) =>
        left.provider.code.localeCompare(right.provider.code),
    );
    return `// GENERATED FILE — do not edit by hand.
// Source: provider-contracts/*/v1/manifest.json (${sorted.length} manifests).
// Regenerate: bun scripts/provider-contracts/build.ts
// Check:      bun scripts/provider-contracts/build.ts --check
#![forbid(unsafe_code)]
#![allow(clippy::all)]

use crate::contracts::*;

pub static PROVIDERS: &[ProviderContract] = &[
${sorted.map((manifest) => provider(manifest)).join(",\n")}
];
`;
}
