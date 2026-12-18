/**
 * Deterministic renderer for provider manuals, OpenAPI 3.1 and AsyncAPI 3.0 documents.
 *
 * Everything returned here is derived solely from the provider manifests. Paths are relative to
 * the repository root (`docs/providers/...`).
 */
import type {
    AuthProfile,
    EndpointSpec,
    FieldSpec,
    ProviderManifest,
} from "./types";

type Json = Record<string, unknown>;
type FileMap = Map<string, string>;

const GENERATED_NOTICE = (manifest: ProviderManifest): string =>
    `<!-- GENERATED FILE. Source: provider-contracts/${manifest.provider.code}/${manifest.contractVersion}/manifest.json. Run: bun scripts/provider-contracts/build.ts -->`;

const cell = (value: unknown): string => {
    if (value === null || value === undefined) return "—";
    const text = typeof value === "string" ? value : JSON.stringify(value);
    return text.replace(/\|/g, "\\|").replace(/\r?\n/g, "<br>");
};

const code = (value: unknown): string => `\`${String(value).replace(/`/g, "\\`")}\``;

const yesNo = (value: boolean): string => (value ? "Yes" : "No");

const jsonBlock = (value: unknown, language = "json"): string =>
    `\`\`\`${language}\n${typeof value === "string" ? value : JSON.stringify(value, null, 2)}\n\`\`\``;

const table = (headers: string[], rows: unknown[][]): string => {
    const head = `| ${headers.map((header) => cell(header)).join(" | ")} |`;
    const separator = `| ${headers.map(() => ":---").join(" | ")} |`;
    if (rows.length === 0) return `${head}\n${separator}\n| ${headers.map(() => "—").join(" | ")} |`;
    return `${head}\n${separator}\n${rows
        .map((row) => `| ${row.map((value) => cell(value)).join(" | ")} |`)
        .join("\n")}`;
};

const fieldTable = (fields: Record<string, FieldSpec>): string => {
    const entries = Object.entries(fields);
    if (entries.length === 0) return "_No fields._";
    return table(
        ["Field", "Type", "Required", "Description", "Constraints"],
        entries.map(([name, spec]) => {
            const constraints: string[] = [];
            if (spec.format) constraints.push(`format: ${code(spec.format)}`);
            if (spec.enum) constraints.push(`enum: ${spec.enum.map(code).join(", ")}`);
            if (spec.default !== undefined) constraints.push(`default: ${code(JSON.stringify(spec.default))}`);
            if (spec.sensitive) constraints.push("sensitive (never log)");
            for (const [key, value] of Object.entries(spec)) {
                if (["type", "required", "description", "enum", "format", "default", "sensitive"].includes(key)) {
                    continue;
                }
                constraints.push(`${key}: ${code(JSON.stringify(value))}`);
            }
            return [
                code(name),
                spec.type,
                yesNo(Boolean(spec.required)),
                spec.description ?? "—",
                constraints.join("; ") || "—",
            ];
        }),
    );
};

const link = (text: string, path: string): string => `[${text}](${path})`;
const providerDocLink = (manifest: ProviderManifest, file: string): string =>
    `${manifest.provider.code}/${manifest.contractVersion}/${file}`;

const formatEndpointSignature = (endpoint: EndpointSpec): string =>
    `${endpoint.method} ${endpoint.path}`;

/* ---------------------------------------------------------------------------------------------
 * Human-readable manuals
 * ------------------------------------------------------------------------------------------- */

function renderReadme(manifest: ProviderManifest): string {
    const { provider, capabilities } = manifest;
    const operationsRows = manifest.operations.map((operation) => [
        code(operation.id),
        operation.name,
        operation.phase,
        yesNo(operation.supported),
        operation.mode,
        operation.endpointIds.map(code).join(", "),
    ]);
    const endpointRows = manifest.endpoints.map((endpoint) => [
        code(endpoint.id),
        code(formatEndpointSignature(endpoint)),
        endpoint.phase,
        endpoint.operation,
        endpoint.auth,
        endpoint.contentTypes.join(", "),
    ]);
    const docLinks: Array<[string, string]> = [
        ["Authentication", "authentication.md"],
        ["Endpoints", "endpoints.md"],
        ["Lifecycle & FSM", "lifecycle.md"],
        ["Webhooks", "webhooks.md"],
        ["Errors", "errors.md"],
        ["Testing & chaos", "testing.md"],
        ["Reconciliation", "reconciliation.md"],
        ["Examples", "examples.md"],
        ["Changelog", "changelog.md"],
        ["OpenAPI 3.1", "openapi.json"],
        ["AsyncAPI 3.0", "asyncapi.json"],
        ["العربية (Arabic)", "ar/README.md"],
    ];
    return `${GENERATED_NOTICE(manifest)}
# ${provider.displayName.en} — Provider Contract (${provider.code} · ${manifest.contractVersion})

**العنوان:** ${provider.displayName.ar} — عقد المزوّد ${code(provider.code)} الإصدار ${code(manifest.contractVersion)}.

> ${provider.description}

This package is the versioned provider contract for **${provider.displayName.en}** (${provider.displayName.ar}). It is the source of truth for the emulated Fake Rails provider API, core emulator fixtures, generated manuals and contract tests. The machine-readable manifest is ${link(`provider-contracts/${provider.code}/${manifest.contractVersion}/manifest.json`, `../../../../provider-contracts/${provider.code}/${manifest.contractVersion}/manifest.json`)}.

## At a glance

| Property | Value |
| :--- | :--- |
| Provider code | ${code(provider.code)} |
| Provider family | ${code(provider.family)} |
| Contract version | ${code(manifest.contractVersion)} (schema ${code(manifest.schemaVersion)}) |
| Display name (EN) | ${provider.displayName.en} |
| Display name (AR) | ${provider.displayName.ar} |
| Operator | ${provider.operator} |
| Kind / country | ${provider.kind} / ${provider.country} |
| Status | ${provider.status} |
| Runtime descriptor rail / gateway | ${code(provider.railCode)} / ${provider.gatewayCodes.map(code).join(", ")} |
| Aliases | ${provider.aliases.map(code).join(", ")} |
| Legacy emulator base path | ${code(provider.basePath)} |
| Versioned provider base path | ${code(provider.providerBasePath)} |
| Blueprint keys | ${provider.blueprintKeys.length > 0 ? provider.blueprintKeys.map(code).join(", ") : "— (descriptor-only family)"} |
| Blueprint rail code | ${provider.blueprintRailCode ? code(provider.blueprintRailCode) : "—"} |
| Collection modes | ${capabilities.collectionModes.map(code).join(", ")} |

### Collection modes

${table(
    ["Mode", "Meaning", "Customer action"],
    capabilities.collectionModeDetails.map((entry) => [code(entry.mode), entry.description, entry.customerAction]),
)}

### Capability flags

${table(
    ["Feature", "Supported"],
    Object.entries(capabilities.features).map(([name, supported]) => [name, yesNo(supported)]),
)}

### Operations

${table(["Operation", "Name", "Phase", "Supported", "Mode", "Endpoints"], operationsRows)}

### Endpoints

${table(["Endpoint", "Method & path", "Phase", "Operation", "Auth", "Content types"], endpointRows)}

### Quick facts

| Item | Value |
| :--- | :--- |
| Auth profile(s) | ${manifest.auth.profiles.map((profile) => `${code(profile.id)} (${profile.type})`).join(", ")} |
| Amount profile | scale ${code(String(manifest.amount.currencyProfile.amountScale))}, precision ${code(String(manifest.amount.currencyProfile.amountPrecision))}, rounding ${code(String(manifest.amount.currencyProfile.rounding))}, wire format ${code(String(manifest.amount.currencyProfile.wireFormat))}, ${code(String(manifest.amount.currencyProfile.defaultCurrency))} |
| Amount range | ${code(String(manifest.amount.currencyProfile.minAmount))} – ${code(String(manifest.amount.currencyProfile.maxAmount))} ${String(manifest.amount.currencyProfile.defaultCurrency)} |
| Webhook signing | ${code(String(manifest.webhooks.signing.algorithm))} ${code(String(manifest.webhooks.signing.canonicalizationMode))} (${code(String(manifest.webhooks.signing.signatureHeader))}) |
| Webhook events | ${manifest.webhooks.events.map((event) => code(event.name)).join(", ")} |
| Statement formats | ${(manifest.reconciliation.statement.formats as string[]).map(code).join(", ")} |
| Test accounts | ${manifest.testing.accounts.length} personas per emulated rail |
| Changelog entries | ${manifest.changelog.length} |

## Documentation map

${docLinks.map(([label, file]) => `- ${link(label, file)}`).join("\n")}

## Generated outputs

All files in this directory are generated from the manifest. Do not edit them by hand.

- Human manual: ${docLinks
        .filter(([, file]) => file.endsWith(".md"))
        .map(([label, file]) => link(label, file))
        .join(", ")}
- Machine-readable: ${link("OpenAPI 3.1", "openapi.json")}, ${link("AsyncAPI 3.0", "asyncapi.json")}
- Manifest: ${link("manifest.json", `../../../../provider-contracts/${provider.code}/${manifest.contractVersion}/manifest.json`)}

Regenerate with:

\`\`\`bash
bun scripts/provider-contracts/build.ts
bun scripts/provider-contracts/build.ts --check
\`\`\`
`;
}

function renderAuthentication(manifest: ProviderManifest): string {
    const profiles = manifest.auth.profiles;
    const profileSections = profiles
        .map((profile) => {
            const details: string[] = [];
            details.push(`- **Profile:** ${code(profile.id)}`);
            details.push(`- **Type:** ${code(profile.type)} (${profile.apply})`);
            details.push(`- **Required:** ${yesNo(profile.required)}`);
            details.push(`- **Credential reference:** ${code(profile.credentialRef)}`);
            details.push(`- **Description:** ${profile.description}`);
            const headerRows = profile.headers.map((header) => [
                code(header.name),
                header.format ? code(header.format) : "—",
                header.description ?? "—",
            ]);
            const credentialRows = profile.credentialFields.map((field) => [
                code(field.name ?? "—"),
                field.type ?? "string",
                yesNo(Boolean(field.sensitive)),
                field.description ?? "—",
            ]);
            const blocks: string[] = [
                `### ${profile.id} — ${profile.type}`,
                "",
                details.join("\n"),
                "",
                "**Headers**",
                "",
                table(["Header", "Format", "Description"], headerRows),
                "",
                "**Credential fields**",
                "",
                table(["Field", "Type", "Sensitive", "Description"], credentialRows),
            ];
            if (profile.tokenEndpoint) {
                blocks.push("", "**Token endpoint**", "", jsonBlock(profile.tokenEndpoint));
            }
            if (profile.signature) {
                blocks.push("", "**Request signature**", "", jsonBlock(profile.signature));
            }
            if (profile.mtls) {
                blocks.push("", "**Mutual TLS**", "", jsonBlock(profile.mtls));
            }
            blocks.push("", "**Rotation policy**", "", jsonBlock(profile.rotation));
            return blocks.join("\n");
        })
        .join("\n\n");

    const initiate = manifest.endpoints.find((endpoint) => endpoint.operation === "initiate") ?? manifest.endpoints[0];
    const firstProfile = profiles[0];
    const sampleHeader = firstProfile?.headers?.[0]?.name;
    const curlHeaders = sampleHeader
        ? `-H '${sampleHeader}: <redacted credential>' \\
  -H 'Content-Type: ${initiate.request.contentType ?? "application/json"}' \\`
        : `-H 'Content-Type: ${initiate.request.contentType ?? "application/json"}' \\`;
    const requestPath = initiate.path.replace(/\{[^}]+\}/g, "DEMO-001");
    const requestBody =
        (initiate.request.example as Json).body !== undefined
            ? (initiate.request.example as Json).body
            : initiate.request.example;
    const curlExample = `curl -X ${initiate.method} "${manifest.provider.basePath}${requestPath}" \\
  ${curlHeaders}
  -d '${JSON.stringify(requestBody)}'`;

    return `${GENERATED_NOTICE(manifest)}
# Authentication — ${manifest.provider.displayName.en}

The provider API authenticates every request before any state mutation. Missing, malformed, expired or wrong-scope credentials return a provider-shaped ${code("401")} or ${code("403")} error and have no side effects.

## Profiles

${profileSections}

## Request example

${jsonBlock(curlExample, "bash")}

## Inbound webhook verification

${jsonBlock(manifest.auth.inboundVerification)}

Webhook signing details are documented in ${link("Webhooks", "webhooks.md")}.

## Credential lifecycle

${jsonBlock(manifest.auth.rotation)}

Credentials are issued, rotated and revoked through the Fake Rails control plane and bound to the provider source, provider environment, execution plane and simulated merchant. Secrets are write-only in portal responses and are redacted from logs.
`;
}

function renderEndpoints(manifest: ProviderManifest): string {
    const opsTable = table(
        ["Operation", "Phase", "Supported", "Mode", "Endpoint ids"],
        manifest.operations.map((operation) => [
            code(operation.id),
            operation.phase,
            yesNo(operation.supported),
            operation.mode,
            operation.endpointIds.map(code).join(", "),
        ]),
    );
    const sections = manifest.endpoints
        .map((endpoint) => {
            const lines: string[] = [
                `### ${endpoint.id} — ${code(formatEndpointSignature(endpoint))}`,
                "",
                endpoint.description ?? endpoint.summary,
                "",
                table(
                    ["Property", "Value"],
                    [
                        ["Endpoint id", code(endpoint.id)],
                        ["Operation", code(endpoint.operation)],
                        ["Related operations", (endpoint.relatedOperations ?? []).map(code).join(", ") || "—"],
                        ["Phase", endpoint.phase],
                        ["Sub-mode", endpoint.subMode ? code(endpoint.subMode) : "—"],
                        ["Auth profile", endpoint.auth === "none" ? "none" : code(endpoint.auth)],
                        ["Idempotency", JSON.stringify(endpoint.idempotency)],
                        ["Content types", endpoint.contentTypes.map(code).join(", ")],
                    ],
                ),
            ];
            if ((endpoint.legacyPaths ?? []).length > 0) {
                lines.push(
                    "",
                    "**Emulator legacy compatibility routes**",
                    "",
                    table(
                        ["Method", "Path"],
                        (endpoint.legacyPaths ?? []).map((legacy) => [code(legacy.method), code(legacy.path)]),
                    ),
                );
            }
            const pathParameters = (endpoint.request.pathParameters ?? []) as Array<Record<string, unknown>>;
            const queryParameters = (endpoint.request.queryParameters ?? []) as Array<Record<string, unknown>>;
            if (pathParameters.length > 0) {
                lines.push(
                    "",
                    "**Path parameters**",
                    "",
                    table(
                        ["Name", "Type", "Required", "Description"],
                        pathParameters.map((param) => [
                            code(param.name),
                            param.type ?? "string",
                            yesNo(Boolean(param.required)),
                            param.description ?? "—",
                        ]),
                    ),
                );
            }
            if (queryParameters.length > 0) {
                lines.push(
                    "",
                    "**Query parameters**",
                    "",
                    table(
                        ["Name", "Type", "Required", "Description", "Enum"],
                        queryParameters.map((param) => [
                            code(param.name),
                            param.type ?? "string",
                            yesNo(Boolean(param.required)),
                            param.description ?? "—",
                            Array.isArray(param.enum) ? (param.enum as unknown[]).map(code).join(", ") : "—",
                        ]),
                    ),
                );
            }
            if (Object.keys(endpoint.request.fields).length > 0) {
                lines.push(
                    "",
                    "**Request schema**",
                    "",
                    fieldTable(endpoint.request.fields),
                    "",
                    "**Request example**",
                    "",
                    jsonBlock(endpoint.request.example),
                );
            } else {
                lines.push("", "**Request example**", "", jsonBlock(endpoint.request.example));
            }
            lines.push(
                "",
                `**Response — HTTP ${endpoint.response.status}** (${code(endpoint.response.contentType)})`,
                "",
            );
            if (Object.keys(endpoint.response.fields).length > 0) {
                lines.push(fieldTable(endpoint.response.fields), "");
            }
            lines.push(
                "**Response example**",
                "",
                jsonBlock(endpoint.response.example),
                "",
                "**Wire status → canonical status**",
                "",
                table(
                    ["Wire status", "Canonical lifecycle state"],
                    Object.entries(endpoint.statusMap).map(([wire, canonical]) => [code(wire), code(canonical)]),
                ),
                "",
                "**Error map**",
                "",
                table(
                    ["Error code", "HTTP status", "Retryable", "Canonical error", "Description"],
                    Object.entries(endpoint.errorMap).map(([errorCode, mapping]) => [
                        code(errorCode),
                        mapping.httpStatus,
                        yesNo(Boolean(mapping.retryable)),
                        mapping.canonicalError ?? "—",
                        mapping.description ?? mapping.message ?? "—",
                    ]),
                ),
            );
            return lines.join("\n");
        })
        .join("\n\n");

    const hosted = manifest.hosted;
    const hostedRows: Array<[string, unknown]> = [
        ["Hosted checkout", hosted.hostedCheckout],
        ["Redirect", hosted.redirect],
        ["Embedded", hosted.embedded],
        ["QR display", hosted.qr],
        ["Deep link", hosted.deepLink],
        ["Push approval", hosted.pushApproval],
        ["Pay code", hosted.payCode],
        ["SDK", hosted.sdk],
    ];
    const hostedSections = hostedRows
        .map(([surface, contract]) => `### ${surface}\n\n${jsonBlock(contract)}`)
        .join("\n\n");

    return `${GENERATED_NOTICE(manifest)}
# Endpoints — ${manifest.provider.displayName.en}

Base paths for this provider:

- Legacy/emulator base path: ${code(manifest.provider.basePath)}
- Versioned provider base path: ${code(manifest.provider.providerBasePath)}

All endpoint paths below are relative to the provider base path. Paths use {parameter} templates; examples substitute a concrete demo value.

## Operation coverage

${opsTable}

## Endpoint catalogue

${sections}

## Hosted, redirect, embedded, QR, push, pay-code and SDK surfaces

${hostedSections}
`;
}

function renderLifecycle(manifest: ProviderManifest): string {
    const { lifecycle } = manifest;
    const transitions = lifecycle.transitions as Array<Record<string, unknown>>;
    const mermaid = [
        "```mermaid",
        "stateDiagram-v2",
        `    [*] --> ${lifecycle.initialState}`,
        ...transitions.map((transition) => {
            const label = transition.trigger ?? transition.event ?? "transition";
            const guard = transition.guard ? ` (${transition.guard})` : "";
            return `    ${transition.from} --> ${transition.to}: ${label}${guard}`;
        }),
        ...lifecycle.terminalStates.map((state) => `    ${state} --> [*]`),
        "```",
    ].join("\n");

    const mappingRows = (lifecycle.statusMappings as Array<Record<string, unknown>>).map((mapping) => [
        mapping.phase ?? "—",
        mapping.selector ?? "—",
        mapping.op ?? "—",
        mapping.value !== undefined ? JSON.stringify(mapping.value) : "—",
        mapping.canonicalStatus ?? "—",
        mapping.canonicalError ?? "—",
        mapping.attemptStatus ?? "—",
    ]);

    return `${GENERATED_NOTICE(manifest)}
# Lifecycle & state machine — ${manifest.provider.displayName.en}

The emulator implements one central payment state machine. Every transition is guarded atomically with idempotency, hold/capture/refund ledger operations and outbox webhook enqueue. Invalid predecessors or unknown references return ${code("409 INVALID_STATE")} / ${code("404 NOT_FOUND")} with no side effects.

## Canonical states

- **States:** ${lifecycle.states.map(code).join(", ")}
- **Initial state:** ${code(lifecycle.initialState)}
- **Terminal states:** ${lifecycle.terminalStates.map(code).join(", ")}

${mermaid}

## Transitions

${table(
    ["From", "To", "Trigger", "Guard / notes"],
    transitions.map((transition) => [
        code(transition.from),
        code(transition.to),
        transition.trigger,
        transition.guard ?? transition.description ?? "—",
    ]),
)}

## Wire status mapping

Provider wire labels map to canonical lifecycle states; the exact wire labels are also listed in each endpoint's status map.

${table(
    ["Wire status", "Canonical state"],
    Object.entries(lifecycle.wireStatuses).map(([wire, canonical]) => [code(wire), code(canonical)]),
)}

## Blueprint status rules

${table(
    ["Phase", "Selector", "Op", "Wire value", "Attempt status", "Canonical error", "Notes"],
    mappingRows,
)}

## Holds and capture

${jsonBlock(lifecycle.holds)}

## Refunds and reversals

${jsonBlock(lifecycle.refunds)}
`;
}

function renderWebhooks(manifest: ProviderManifest): string {
    const { webhooks } = manifest;
    const signing = webhooks.signing as Json;
    const correlation = webhooks.correlation as Json;
    const envelope = webhooks.envelope as Json;
    const verificationSteps = Array.isArray(signing.verificationSteps)
        ? (signing.verificationSteps as unknown[]).map((step, index) => `${index + 1}. ${String(step)}`).join("\n")
        : "- Verify the signature header with the provider webhook secret before processing.\n- Deduplicate using the documented correlation fields.\n- Acknowledge quickly and process idempotently.";
    const channels = webhooks.channels ?? [];
    const channelSection =
        channels.length > 0
            ? `\n## Blueprint confirmation channels\n\n${table(
                  ["Type", "Rail", "Path token", "Verify method", "Signature header", "Timestamp tolerance", "Event map", "Must inquire", "Ack status"],
                  channels.map((channel) => [
                      channel.type ?? "—",
                      channel.railCode ?? "—",
                      code(channel.pathToken ?? "—"),
                      channel.verifyMethod ?? "—",
                      channel.signatureHeader ?? "—",
                      channel.timestampToleranceSec ?? "—",
                      channel.eventMap ? JSON.stringify(channel.eventMap) : "—",
                      channel.mustInquire ?? "—",
                      channel.ackStatus ?? "—",
                  ]),
              )}\n`
            : "";

    return `${GENERATED_NOTICE(manifest)}
# Webhooks — ${manifest.provider.displayName.en}

Webhooks are signed outbound HTTPS callbacks delivered from Fake Rails to the merchant/core inbound endpoint bound to the same execution plane. The provider never reaches across planes.

## Envelope

- **Content type:** ${code(envelope.contentType)}
- **Event field:** ${code(envelope.eventField)}
- **Correlation fields:** ${(Array.isArray(envelope.correlationFields) ? envelope.correlationFields : []).map(code).join(", ")}

${jsonBlock(envelope.example)}

## Signing

${table(
    ["Property", "Value"],
    Object.entries(signing).map(([key, value]) => [
        code(key),
        value === null || value === undefined
            ? "—"
            : typeof value === "object"
              ? JSON.stringify(value)
              : String(value),
    ]),
)}

### Verification steps

${verificationSteps}

### Reproducible signing profile

${jsonBlock({
    profileId: signing.profileId,
    algorithm: signing.algorithm,
    canonicalizationMode: signing.canonicalizationMode,
    outputEncoding: signing.outputEncoding,
    secretEncoding: signing.secretEncoding,
    signatureHeader: signing.signatureHeader,
    timestampHeader: signing.timestampHeader ?? null,
    timestampToleranceSeconds: signing.timestampToleranceSeconds ?? 0,
    canonicalString: signing.canonicalString ?? null,
})}

## Correlation and deduplication

${jsonBlock(correlation)}

## Events

${table(
    ["Event", "Description", "Wire status", "Canonical status"],
    webhooks.events.map((event) => [
        code(event.name),
        event.description,
        event.wireStatus ?? "—",
        event.canonicalStatus ?? "—",
    ]),
)}

## Retry and acknowledgement

### Retry policy

${jsonBlock(webhooks.retry)}

### Acknowledgement

${jsonBlock(webhooks.acknowledgement)}
${channelSection}`;
}

function renderErrors(manifest: ProviderManifest): string {
    const envelope = manifest.errors.envelope as Json;
    const catalog = manifest.errors.catalog;
    const endpointErrors = manifest.endpoints.map((endpoint) => [
        code(endpoint.id),
        endpoint.errorMap ? Object.keys(endpoint.errorMap).map(code).join(", ") : "—",
    ]);
    return `${GENERATED_NOTICE(manifest)}
# Errors — ${manifest.provider.displayName.en}

Provider errors use a stable envelope with a machine-readable code, a human-readable message and the provider reference when available.

## Error envelope

${jsonBlock(envelope)}

## Error catalogue

${table(
    ["Code", "HTTP status", "Retryable", "Canonical error", "Classification", "Description"],
    catalog.map((entry) => [
        code(entry.code),
        entry.httpStatus,
        yesNo(Boolean(entry.retryable)),
        entry.canonicalError ?? "—",
        entry.classification ?? "—",
        entry.description,
    ]),
)}

## Per-endpoint error maps

${table(["Endpoint", "Error codes"], endpointErrors)}

Provider-specific wire errors are mapped to canonical errors in the lifecycle status rules (see ${link("Lifecycle", "lifecycle.md")}). Retryable OTP errors never trip the route circuit breaker; terminal declines and gateway faults do.
`;
}

function renderTesting(manifest: ProviderManifest): string {
    const { testing } = manifest;
    const accountRows = testing.accounts.map((account, index) => [
        index + 1,
        account.kind ?? "account",
        account.holderName,
        code(account.identifier),
        account.status,
        account.availableBalanceLyd,
        account.dailyLimitLyd ?? "—",
        account.dailySpentLyd ?? "—",
        account.staticOtp ?? "—",
        account.presetFault ?? "—",
        account.notes ?? "—",
    ]);
    const scenarioRows = testing.scenarios.map((scenario) => [
        code(scenario.id),
        scenario.name ?? "—",
        scenario.description ?? "—",
        scenario.overallFailureChancePercent ?? "—",
        scenario.expectedEffect ?? scenario.behavior ?? "—",
    ]);
    const magicRows = testing.magicInputs.map((entry) => [
        code(entry.input),
        entry.inputType ?? "value",
        entry.effect ?? entry.failureMode ?? "—",
        entry.phase ?? "—",
        entry.description ?? "—",
    ]);
    const chaosRows = testing.chaosModes.map((mode) => [
        code(mode.mode ?? mode.id),
        mode.phase ?? "—",
        mode.description ?? "—",
    ]);
    const modeDetails = manifest.capabilities.collectionModeDetails.map((entry) => [
        code(entry.mode),
        entry.description,
        entry.customerAction,
    ]);
    return `${GENERATED_NOTICE(manifest)}
# Testing & chaos — ${manifest.provider.displayName.en}

The provider is deterministic and exposes test accounts, scenario presets, magic inputs and the ten chaos fault modes. Test fixtures are namespaced by execution plane and simulated merchant; resetting or mutating sandbox state can never touch Live state.

## Collection modes

${table(["Mode", "Description", "Customer action"], modeDetails)}

## Test account conventions

${jsonBlock(testing.accountConventions)}

### Seeded personas

${table(
    ["#", "Kind", "Holder", "Identifier", "Status", "Available (LYD)", "Daily limit", "Daily spent", "Static OTP", "Preset fault", "Notes"],
    accountRows,
)}

## Scenario presets

${table(["Preset", "Name", "Description", "Failure chance %", "Behaviour"], scenarioRows)}

## Magic inputs

${table(["Input", "Input type", "Effect", "Phase", "Description"], magicRows)}

## Chaos fault modes

${table(["Mode", "Phase", "Description"], chaosRows)}

## Example execution flow

1. Obtain a credential from the control plane and call ${code("GET /credential/check")}.
2. Call the ${code("initiate")} endpoint with a seeded persona identifier and inspect the client action (OTP form, redirect, embedded session, QR, deep link, push approval or pay code).
3. Complete the ${code("submit")} / ${code("verify")} steps, then inspect the emitted webhook and statement.
4. Use ${code("refund")} or ${code("reversal")} to exercise cumulative caps and clearing movements.

Request/response examples for every lifecycle step are in ${link("Examples", "examples.md")}; OpenAPI schemas are in ${link("openapi.json", "openapi.json")}.
`;
}

function renderReconciliation(manifest: ProviderManifest): string {
    const statement = manifest.reconciliation.statement as Json;
    const statementEndpoint = manifest.endpoints.find(
        (endpoint) => endpoint.id === (statement.endpointId as string),
    );
    const queryParams = (statement.queryParams as Array<Record<string, unknown>> | undefined) ?? [];
    return `${GENERATED_NOTICE(manifest)}
# Reconciliation — ${manifest.provider.displayName.en}

## Settlement statement

${table(
    ["Property", "Value"],
    [
        ["Endpoint", statementEndpoint ? code(`${statementEndpoint.method} ${statementEndpoint.path}`) + ` (${link("endpoint", "endpoints.md")})` : code(statement.endpointId)],
        ["Formats", (statement.formats as string[]).map(code).join(", ")],
        ["CSV columns", (statement.csvColumns as string[]).map(code).join(", ")],
        ["Settled statuses", (statement.settledStatuses as string[]).map(code).join(", ")],
        ["Default currency", code(statement.currency ?? manifest.amount.currencyProfile.defaultCurrency)],
        ["CSV contract", statement.csvFormat ?? "RFC 4180 quoting with formula-injection guard"],
        ["Pagination / truncation", JSON.stringify(statement.pagination ?? {})],
        ["Stored artifact", JSON.stringify(statement.artifact ?? {})],
    ],
)}

### Query parameters

${table(
    ["Name", "Type", "Required", "Description", "Enum"],
    queryParams.map((param) => [
        code(param.name),
        param.type ?? "string",
        yesNo(Boolean(param.required)),
        param.description ?? "—",
        Array.isArray(param.enum) ? (param.enum as unknown[]).map(code).join(", ") : "—",
    ]),
)}

### JSON statement shape

${jsonBlock({
    provider_reference: "FK-DEMO-0001",
    our_reference: "REF-DEMO-001",
    amount: "10.5000",
    fee: "0.1000",
    currency: "LYD",
    status: "PAID",
    settled_at: "2026-12-17T00:00:00.000Z",
})}

### CSV example

\`\`\`csv
${(statement.csvColumns as string[]).join(",")}
FK-DEMO-0001,REF-DEMO-001,10.5000,0.1000,LYD,PAID,2026-12-17T00:00:00.000Z
\`\`\`

## Clearing and settlement

${jsonBlock(manifest.reconciliation.clearing)}

## Reconciliation workflow

1. Fetch the statement for the settlement window in CSV, JSON or XLSX form.
2. Match provider lines by ${code(String(manifest.webhooks.correlation.referenceField))} and ${code(String(manifest.webhooks.correlation.providerReferenceField))}.
3. Settled statuses are ${(statement.settledStatuses as string[]).map(code).join(", ")}; refunds and reversals are included as negative clearing entries.
4. Compare gateway fees and settlement amounts. \`FILE_HASH\`-style idempotency prevents duplicate ingestion.
5. Discrepancies are surfaced as reconciliation items/operator cases; the append-only PG ledger is corrected only through approved adjustments, never rewritten.
`;
}

function renderChangelog(manifest: ProviderManifest): string {
    const entries = manifest.changelog
        .map((entry) => {
            const changes = Array.isArray(entry.changes) ? (entry.changes as unknown[]) : [];
            return `## ${entry.version} — ${entry.date}

- **Status:** ${entry.status ?? "released"}
- **Breaking:** ${entry.breaking ? "Yes" : "No"}
- **Summary:** ${entry.summary ?? ""}

${changes.map((change) => `- ${String(change)}`).join("\n")}
`;
        })
        .join("\n");
    return `${GENERATED_NOTICE(manifest)}
# Changelog — ${manifest.provider.displayName.en}

Released provider contract versions are immutable. A breaking change requires a new contract version; additive changes are recorded here and in the manifest.

${entries}`;
}

function renderExamples(manifest: ProviderManifest): string {
    const sections = manifest.examples
        .map((example) => {
            const kind = example.kind === "webhook" ? "Webhook example" : `Endpoint: ${code(example.endpointId)}`;
            const lines: string[] = [`## ${example.name}`, "", `- **Kind:** ${kind}`];
            if (example.event) lines.push(`- **Event:** ${code(example.event)}`);
            if (example.description) lines.push(`- **Description:** ${example.description}`);
            lines.push("", "**Request**", "", jsonBlock(example.request));
            lines.push("", "**Response**", "", jsonBlock(example.response));
            if (example.notes) lines.push("", `> ${example.notes}`);
            return lines.join("\n");
        })
        .join("\n\n");
    return `${GENERATED_NOTICE(manifest)}
# Examples — ${manifest.provider.displayName.en}

Every example is validated by the contract test and must stay consistent with its endpoint definition and the generated OpenAPI operation.

${sections}`;
}

/* ---------------------------------------------------------------------------------------------
 * OpenAPI 3.1
 * ------------------------------------------------------------------------------------------- */

const toOpenApiType = (type: string): string => {
    switch (type) {
        case "integer":
            return "integer";
        case "number":
            return "number";
        case "boolean":
            return "boolean";
        case "object":
            return "object";
        case "array":
            return "array";
        default:
            return "string";
    }
};

function fieldToSchema(spec: FieldSpec): Json {
    const schema: Json = {
        type: toOpenApiType(spec.type),
    };
    if (spec.type !== schema.type) schema["x-field-type"] = spec.type;
    if (spec.description) schema.description = spec.description;
    if (spec.enum) schema.enum = spec.enum;
    if (spec.format) schema.format = spec.format as string;
    if (spec.default !== undefined) schema.default = spec.default;
    if (spec.sensitive) schema["x-sensitive"] = true;
    return schema;
}

function objectSchema(fields: Record<string, FieldSpec>): Json {
    const required = Object.entries(fields)
        .filter(([, spec]) => spec.required === true)
        .map(([name]) => name);
    const schema: Json = {
        type: "object",
        properties: Object.fromEntries(
            Object.entries(fields).map(([name, spec]) => [name, fieldToSchema(spec)]),
        ),
    };
    if (required.length > 0) schema.required = required;
    return schema;
}

const pascal = (value: string): string =>
    value
        .split(/[^A-Za-z0-9]+/)
        .filter(Boolean)
        .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
        .join("") || "Schema";

const camel = (value: string): string => {
    const pascalValue = pascal(value);
    return pascalValue.charAt(0).toLowerCase() + pascalValue.slice(1);
};

function securitySchemeFor(profile: AuthProfile): Json {
    switch (profile.type) {
        case "API_KEY": {
            const header = profile.headers[0];
            return {
                type: "apiKey",
                in: "header",
                name: header?.name ?? "X-API-KEY",
                description: profile.description,
            };
        }
        case "PERMANENT_TOKEN":
        case "TOKEN_ENDPOINT":
            return {
                type: "http",
                scheme: "bearer",
                bearerFormat: "JWT or opaque provider token",
                description: profile.description,
            };
        case "BASIC":
            return {
                type: "http",
                scheme: "basic",
                description: profile.description,
            };
        case "REQUEST_SIGNATURE": {
            const header = profile.headers[0];
            return {
                type: "apiKey",
                in: "header",
                name: header?.name ?? "X-API-KEY",
                description: `${profile.description} Signature headers: ${profile.headers
                    .map((entry) => entry.name)
                    .filter(Boolean)
                    .join(", ")}.`,
            };
        }
        case "MUTUAL_TLS":
            return {
                type: "mutualTLS",
                description: profile.description,
            };
        default: {
            const header = profile.headers[0];
            return {
                type: "apiKey",
                in: "header",
                name: header?.name ?? "X-Auth",
                description: profile.description,
            };
        }
    }
}

function renderOpenApi(manifest: ProviderManifest): Json {
    const { provider } = manifest;
    const securitySchemes: Json = {};
    for (const profile of manifest.auth.profiles) {
        securitySchemes[profile.id] = securitySchemeFor(profile);
    }

    const schemas: Json = {
        ErrorEnvelope: {
            type: "object",
            description: "Provider-shaped error returned for validation, auth, state and gateway failures.",
            properties: {
                status: { type: "string", enum: ["FAILED"], description: "Provider wire status." },
                success: { type: "boolean", const: false },
                error: { type: "string", description: "Stable machine-readable error code." },
                error_code: { type: "string", description: "Alias of error used by older provider responses." },
                message: { type: "string", description: "Human-readable error message." },
                reference: { type: "string", description: "Attempt/merchant reference when present." },
                ActionCode: { type: "string", description: "Provider-specific wire action code when applicable." },
            },
            required: ["status", "success", "error", "message"],
        },
        WebhookEnvelope: {
            type: "object",
            description: `Signed ${provider.displayName.en} webhook payload.`,
            properties: {
                event: { type: "string", description: "Event name from the webhook catalogue." },
                reference: { type: "string" },
                our_reference: { type: "string" },
                provider_reference: { type: "string" },
                transaction_id: { type: "string" },
                network_reference: { type: ["string", "null"] },
                amount: { type: "string", description: "Settled or requested amount in LYD wire format." },
                currency: { type: "string", default: "LYD" },
                status: { type: "string", description: "Provider wire status." },
                env: { type: "string", enum: ["LIVE", "SANDBOX"] },
                environment: { type: "string", enum: ["LIVE", "SANDBOX"] },
            },
            required: ["event", "reference", "our_reference", "provider_reference", "amount", "currency", "status"],
        },
    };

    const tags = [...new Set(manifest.endpoints.map((endpoint) => endpoint.phase))].map((phase) => ({
        name: phase,
        description: `${phase} lifecycle endpoints for ${provider.displayName.en}.`,
    }));

    const paths: Json = {};

    for (const endpoint of manifest.endpoints) {
        const requestSchemaName = `${pascal(endpoint.id)}Request`;
        const responseSchemaName = `${pascal(endpoint.id)}Response`;
        if (Object.keys(endpoint.request.fields).length > 0) {
            schemas[requestSchemaName] = objectSchema(endpoint.request.fields);
        }
        if (
            Object.keys(endpoint.response.fields).length > 0 &&
            endpoint.response.contentType.includes("json")
        ) {
            schemas[responseSchemaName] = objectSchema(endpoint.response.fields);
        }

        const operation: Json = {
            operationId: camel(endpoint.id),
            summary: endpoint.summary,
            description: endpoint.description ?? endpoint.summary,
            tags: [endpoint.phase],
            "x-phase": endpoint.phase,
            "x-operation": endpoint.operation,
            ...(endpoint.relatedOperations ? { "x-related-operations": endpoint.relatedOperations } : {}),
            ...(endpoint.subMode ? { "x-sub-mode": endpoint.subMode } : {}),
            ...(endpoint.auth !== "none" ? { security: [{ [endpoint.auth]: [] }] } : {}),
            "x-content-types": endpoint.contentTypes,
            "x-idempotency": endpoint.idempotency,
            "x-status-map": endpoint.statusMap,
            "x-error-map": endpoint.errorMap,
        };
        if ((endpoint.legacyPaths ?? []).length > 0) {
            operation["x-legacy-paths"] = endpoint.legacyPaths;
        }

        const parameters: Json[] = [];
        for (const pathParam of endpoint.path.matchAll(/\{([^}]+)\}/g)) {
            const name = pathParam[1];
            parameters.push({
                name,
                in: "path",
                required: true,
                schema: { type: "string" },
                description: `Path parameter ${name}.`,
            });
        }
        for (const param of (endpoint.request.pathParameters ?? []) as Array<Record<string, unknown>>) {
            if (!parameters.some((entry) => entry.name === param.name)) {
                parameters.push({
                    name: param.name,
                    in: "path",
                    required: true,
                    schema: { type: toOpenApiType(String(param.type ?? "string")) },
                    description: param.description ?? `Path parameter ${String(param.name)}.`,
                });
            }
        }
        for (const param of (endpoint.request.queryParameters ?? []) as Array<Record<string, unknown>>) {
            parameters.push({
                name: param.name,
                in: "query",
                required: Boolean(param.required),
                schema: {
                    type: toOpenApiType(String(param.type ?? "string")),
                    ...(Array.isArray(param.enum) ? { enum: param.enum } : {}),
                },
                description: param.description ?? "—",
            });
        }
        // Extra auth headers (e.g. timestamp/signature) are documented as header parameters.
        const authProfile = manifest.auth.profiles.find((profile) => profile.id === endpoint.auth);
        if (authProfile) {
            const securityHeaders = new Set(authProfile.headers.slice(0, 1));
            for (const header of authProfile.headers) {
                if (header.name && !securityHeaders.has(header)) {
                    parameters.push({
                        name: header.name,
                        in: "header",
                        required: Boolean(header.required ?? true),
                        schema: { type: "string" },
                        description: header.description ?? `Authentication header (${header.format ?? "value"}).`,
                    });
                }
            }
        }
        if (parameters.length > 0) operation.parameters = parameters;

        if (endpoint.request.contentType && Object.keys(endpoint.request.fields).length > 0) {
            operation.requestBody = {
                required: true,
                content: {
                    [endpoint.request.contentType]: {
                        schema: { $ref: `#/components/schemas/${requestSchemaName}` },
                        example: endpoint.request.example,
                    },
                },
            };
        }

        const responses: Json = {};
        const successContentType = endpoint.response.contentType || "application/json";
        const successSchema = successContentType.includes("json")
            ? { $ref: `#/components/schemas/${responseSchemaName}` }
            : {
                  type: "string",
                  description: `Response body in ${successContentType}. Columns: ${Object.keys(endpoint.response.fields).join(", ") || "n/a"}.`,
              };
        responses[String(endpoint.response.status)] = {
            description: `${endpoint.summary} response.`,
            content: {
                [successContentType]: {
                    schema: successSchema,
                    ...(endpoint.response.example !== undefined ? { example: endpoint.response.example } : {}),
                },
            },
        };
        const errorStatuses = new Map<number, string[]>();
        for (const [errorCode, mapping] of Object.entries(endpoint.errorMap)) {
            const status = Number(mapping.httpStatus);
            if (!Number.isFinite(status) || status === endpoint.response.status) continue;
            const list = errorStatuses.get(status) ?? [];
            list.push(errorCode);
            errorStatuses.set(status, list);
        }
        for (const [status, codes] of [...errorStatuses.entries()].sort((left, right) => left[0] - right[0])) {
            responses[String(status)] = {
                description: `Provider error response (${codes.join(", ")}).`,
                content: {
                    "application/json": {
                        schema: { $ref: "#/components/schemas/ErrorEnvelope" },
                    },
                },
            };
        }
        operation.responses = responses;

        const pathItem = (paths[endpoint.path] as Json | undefined) ?? {};
        pathItem[endpoint.method.toLowerCase()] = operation;
        paths[endpoint.path] = pathItem;
    }

    // Ordering by path/method makes the generated spec stable regardless of endpoint insertion.
    const orderedPaths: Json = {};
    for (const path of Object.keys(paths).sort()) {
        const methods = paths[path] as Json;
        const orderedMethods: Json = {};
        for (const method of Object.keys(methods).sort()) orderedMethods[method] = methods[method];
        orderedPaths[path] = orderedMethods;
    }

    const webhooks: Json = {};
    for (const event of manifest.webhooks.events) {
        const name = camel(String(event.name));
        webhooks[name] = {
            post: {
                operationId: `on${pascal(String(event.name))}`,
                summary: String(event.description),
                tags: ["Webhook"],
                requestBody: {
                    required: true,
                    content: {
                        "application/json": {
                            schema: { $ref: "#/components/schemas/WebhookEnvelope" },
                            example: manifest.webhooks.envelope.example,
                        },
                    },
                },
                responses: {
                    [String((manifest.webhooks.acknowledgement as Json).status ?? 200)]: {
                        description: "Merchant acknowledgement.",
                    },
                },
                "x-event-name": event.name,
                "x-wire-status": event.wireStatus,
                "x-canonical-status": event.canonicalStatus,
            },
        };
    }

    return {
        openapi: "3.1.0",
        jsonSchemaDialect: "https://json-schema.org/draft/2020-12/schema",
        info: {
            title: `${provider.displayName.en} Provider API`,
            version: manifest.contractVersion,
            summary: `${provider.displayName.en} (${provider.displayName.ar}) emulated provider API contract.`,
            description: provider.description,
            "x-provider-code": provider.code,
            "x-provider-family": provider.family,
            "x-contract-version": manifest.contractVersion,
            "x-schema-version": manifest.schemaVersion,
        },
        servers: [
            { url: provider.basePath, description: "Emulated Fake Rails provider base path." },
            { url: provider.providerBasePath, description: "Versioned provider base path." },
        ],
        tags,
        security: manifest.auth.profiles[0] ? [{ [manifest.auth.profiles[0].id]: [] }] : [],
        paths: orderedPaths,
        webhooks,
        components: {
            schemas,
            securitySchemes,
            responses: {
                ErrorResponse: {
                    description: "Provider-shaped error response.",
                    content: {
                        "application/json": {
                            schema: { $ref: "#/components/schemas/ErrorEnvelope" },
                        },
                    },
                },
            },
        },
        "x-provider": provider,
        "x-contract-version": manifest.contractVersion,
        "x-capabilities": manifest.capabilities,
        "x-operations": manifest.operations.map((operation) => ({
            id: operation.id,
            phase: operation.phase,
            supported: operation.supported,
            mode: operation.mode,
            endpointIds: operation.endpointIds,
        })),
        "x-lifecycle": {
            states: manifest.lifecycle.states,
            initialState: manifest.lifecycle.initialState,
            terminalStates: manifest.lifecycle.terminalStates,
            wireStatuses: manifest.lifecycle.wireStatuses,
        },
        "x-webhooks": {
            signing: manifest.webhooks.signing,
            correlation: manifest.webhooks.correlation,
            events: manifest.webhooks.events,
            retry: manifest.webhooks.retry,
            acknowledgement: manifest.webhooks.acknowledgement,
        },
        "x-hosted": manifest.hosted,
        "x-reconciliation": manifest.reconciliation,
    };
}

/* ---------------------------------------------------------------------------------------------
 * AsyncAPI 3.0
 * ------------------------------------------------------------------------------------------- */

function renderAsyncApi(manifest: ProviderManifest): Json {
    const { provider, webhooks } = manifest;
    const signing = webhooks.signing as Json;
    const signatureHeader = String(signing.signatureHeader ?? "X-Signature");
    const timestampHeader = typeof signing.timestampHeader === "string" ? signing.timestampHeader : null;

    const headerProperties: Json = {
        [signatureHeader]: {
            type: "string",
            description: `Provider signature (${String(signing.algorithm)} / ${String(signing.canonicalizationMode)} / ${String(signing.outputEncoding)}).`,
        },
    };
    if (timestampHeader) {
        headerProperties[timestampHeader] = {
            type: "string",
            description: `Timestamp used in the signed canonical string (tolerance ${String(signing.timestampToleranceSeconds ?? 300)}s).`,
        };
    }
    headerProperties["x-fake-rails-event"] = {
        type: "string",
        description: "Canonical provider event name (for emulator diagnostics).",
    };

    const schemas: Json = {
        WebhookEnvelope: {
            type: "object",
            description: `Common ${provider.displayName.en} webhook payload fields.`,
            properties: {
                event: { type: "string" },
                reference: { type: "string" },
                our_reference: { type: "string" },
                provider_reference: { type: "string" },
                transaction_id: { type: "string" },
                network_reference: { type: ["string", "null"] },
                amount: { type: "string" },
                currency: { type: "string" },
                status: { type: "string" },
                env: { type: "string" },
                environment: { type: "string" },
            },
            required: ["event", "reference", "our_reference", "provider_reference", "amount", "currency", "status"],
        },
        ErrorEnvelope: {
            type: "object",
            properties: {
                error: { type: "string" },
                message: { type: "string" },
                status: { type: "string" },
                reference: { type: "string" },
            },
            required: ["error", "message"],
        },
    };

    const channels: Json = {};
    const operations: Json = {};
    const messages: Json = {};

    for (const event of webhooks.events) {
        const eventName = String(event.name);
        const messageKey = pascal(eventName);
        const channelKey = camel(eventName);
        const operationKey = `send${messageKey}`;
        const payloadSchemaName = `${messageKey}Payload`;
        schemas[payloadSchemaName] = {
            allOf: [
                { $ref: "#/components/schemas/WebhookEnvelope" },
                {
                    type: "object",
                    properties: {
                        event: { const: eventName, type: "string" },
                        status: { const: event.wireStatus, type: "string" },
                    },
                },
            ],
            example: (webhooks.envelope as Json).example,
        };
        messages[messageKey] = {
            name: eventName,
            title: `${provider.displayName.en} — ${eventName}`,
            summary: event.description,
            contentType: "application/json",
            headers: {
                type: "object",
                properties: headerProperties,
                required: [signatureHeader],
            },
            correlationId: {
                description: `Correlate the callback using ${String((webhooks.correlation as Json).referenceField)} (and ${String((webhooks.correlation as Json).dedupeKeyField ?? "event_id")} for dedupe).`,
                location: `$message.payload#/${String((webhooks.correlation as Json).referenceField)}`,
            },
            payload: { $ref: `#/components/schemas/${payloadSchemaName}` },
            "x-wire-status": event.wireStatus,
            "x-canonical-status": event.canonicalStatus,
            "x-event-name": eventName,
        };
        channels[channelKey] = {
            address: eventName,
            title: `${eventName} webhook`,
            description: event.description,
            messages: {
                [channelKey]: { $ref: `#/components/messages/${messageKey}` },
            },
            "x-canonical-status": event.canonicalStatus,
        };
        operations[operationKey] = {
            action: "send",
            channel: { $ref: `#/channels/${channelKey}` },
            summary: `Deliver ${eventName} to the merchant inbound channel.`,
            description: `Signed provider callback for ${provider.displayName.en} (${provider.displayName.ar}).`,
            messages: [{ $ref: `#/channels/${channelKey}/messages/${channelKey}` }],
        };
    }

    const ordering = (value: Json): Json => {
        const output: Json = {};
        for (const key of Object.keys(value).sort()) output[key] = value[key];
        return output;
    };

    return {
        asyncapi: "3.0.0",
        id: `urn:payment-gateway:provider-contracts:${provider.code}:${manifest.contractVersion}`,
        info: {
            title: `${provider.displayName.en} Provider Webhooks`,
            version: manifest.contractVersion,
            description: `${provider.description} Signed outbound webhook contract for ${provider.displayName.en} (${provider.displayName.ar}).`,
            "x-provider-code": provider.code,
            "x-provider-family": provider.family,
            "x-contract-version": manifest.contractVersion,
        },
        defaultContentType: "application/json",
        servers: {
            merchantCallback: {
                host: "merchant.example",
                protocol: "https",
                description:
                    "HTTPS callback target bound to the execution plane and provider integration. The Fake Rails control plane only delivers to allowlisted hosts.",
                "x-provider-code": provider.code,
            },
        },
        channels: ordering(channels),
        operations: ordering(operations),
        components: {
            messages: ordering(messages),
            schemas: ordering(schemas),
            securitySchemes: {
                webhookSignature: {
                    type: "httpApiKey",
                    name: signatureHeader,
                    in: "header",
                    description: `Provider webhook signature (${String(signing.canonicalizationMode)}).`,
                },
            },
        },
        "x-provider": provider,
        "x-signing": webhooks.signing,
        "x-correlation": webhooks.correlation,
        "x-retry": webhooks.retry,
        "x-acknowledgement": webhooks.acknowledgement,
        "x-envelope": webhooks.envelope,
    };
}

/* ------------------------------------------------------------------------------------------
 * Arabic manuals (OD-11)
 * ---------------------------------------------------------------------------------------- */

const ARABIC_ERROR_DESCRIPTIONS: Record<string, string> = {
    ACCOUNT_BLOCKED: "حساب العميل التجريبي محظور.",
    ACCOUNT_EXPIRED: "حساب أو وسيلة العميل التجريبي منتهية الصلاحية.",
    ACCOUNT_FROZEN: "حساب العميل التجريبي مجمّد.",
    AMOUNT_INVALID: "المبلغ غير صالح أو خارج النطاق أو لا يطابق ملف عملة المزوّد.",
    CAPTURE_EXCEEDS_AVAILABLE: "مبلغ الحجز/التحصيل يتجاوز المبلغ المتبقي المحجوز أو المصرّح به.",
    CAPTURE_HOLD_NOT_ACTIVE: "الحجز مُحرَّر أو منتهي أو غير مفتوح ولا يمكن تحصيله.",
    FORBIDDEN_CREDENTIAL: "بيانات الاعتماد صالحة لكنها تفتقر إلى النطاق المطلوب أو مرتبطة بمستوى/تاجر آخر.",
    GATEWAY_FAULT: "عطل أو انقطاع محاكى في بوابة المزوّد.",
    IDEMPOTENCY_CONFLICT: "أُعيد استخدام مفتاح Idempotency مع جسم طلب مختلف.",
    IDEMPOTENCY_IN_PROGRESS: "طلب بالمفتاح نفسه ما زال قيد التنفيذ؛ أعد المحاولة بعد اكتماله.",
    INSUFFICIENT_FUNDS: "رصيد حساب العميل التجريبي غير كافٍ.",
    INVALID_OTP: "رمز التحقق غير صحيح؛ تعود المحاولة إلى AWAITING_CUSTOMER ما دامت المحاولات متاحة.",
    INVALID_REQUEST: "فشل التحقق من جسم الطلب أو الاستعلام أو المسار.",
    INVALID_STATE: "العملية غير صالحة للحالة الحالية لدورة حياة الدفعة.",
    INVALID_WINDOW: "نافذة كشف الحساب من/إلى غير صالحة أو تاريخ البداية بعد النهاية.",
    LIMIT_EXCEEDED: "تم تجاوز الحد اليومي المحاكى للعميل.",
    NOT_REFUNDABLE: "الدفعة غير محصّلة/مسوّاة ولا يمكن ردّها.",
    OTP_ATTEMPTS_EXCEEDED: "تم بلوغ الحد الأقصى لمحاولات رمز التحقق؛ رُفضت الدفعة.",
    OTP_REQUIRED: "رمز التحقق مطلوب لتأكيد هذه العملية (OTP_PULL أو HYBRID).",
    RATE_LIMITED: "تم تجاوز حد المعدل للمزوّد أو المحاكي.",
    REFUND_EXCEEDS_CAPTURED_AMOUNT: "مجموع المبالغ المستردّة سيتجاوز المبلغ المحصّل.",
    TIMEOUT: "مهلة أو تعليق محاكى في المزوّد.",
    UNAUTHENTICATED: "بيانات اعتماد المزوّد مفقودة أو غير صالحة.",
    UNKNOWN_GATEWAY: "رمز المزوّد أو البوابة غير معروف.",
    UNKNOWN_RAIL_ENDPOINT: "نقطة النهاية غير معروفة لهذا المزوّد.",
    UNKNOWN_REFERENCE: "لا توجد دفعة بالمرجع المقدَّم.",
    UNSUPPORTED_CURRENCY: "العملة غير مدعومة في عقد هذا المزوّد.",
    WEBHOOK_URL_NOT_ALLOWED: "مضيف عنوان URL للويب هوك ليس ضمن قائمة العناوين المسموحة.",
    WRONG_OTP: "اسم بديل لرمز التحقق غير الصحيح.",
};

const arabicErrorDescription = (codeName: string, fallback: string): string =>
    ARABIC_ERROR_DESCRIPTIONS[codeName] ?? fallback;

const arabicDocLinks = (manifest: ProviderManifest): string => {
    const base = `${manifest.provider.code}/${manifest.contractVersion}`;
    return [
        ["نظرة عامة", `${base}/ar/README.md`],
        ["البدء السريع", `${base}/ar/getting-started.md`],
        ["المصادقة", `${base}/ar/authentication.md`],
        ["الأخطاء", `${base}/ar/errors.md`],
    ]
        .map(([label, path]) => link(label, path))
        .join(" · ");
};

function renderArabicReadme(manifest: ProviderManifest): string {
    const { provider, capabilities } = manifest;
    const modes = capabilities.collectionModes.map((mode) => {
        const detail = capabilities.collectionModeDetails.find((entry) => entry.mode === mode);
        return [
            code(mode),
            detail ? arabicModeDescription(mode) : "—",
            detail ? detail.customerAction : "—",
        ];
    });
    return `${GENERATED_NOTICE(manifest)}
# ${provider.displayName.ar} — نظرة عامة على عقد المزوّد (${code(provider.code)} · ${manifest.contractVersion})

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **${provider.displayName.ar}** (${provider.displayName.en}). المصدر الرسمي الكامل هو ملف البيان \`provider-contracts/${provider.code}/${manifest.contractVersion}/manifest.json\` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | ${code(provider.code)} |
| العائلة | ${code(provider.family)} |
| الإصدار | ${code(manifest.contractVersion)} (المخطط ${code(manifest.schemaVersion)}) |
| المشغّل | ${provider.operator} |
| النوع / البلد | ${provider.kind} / ${provider.country} |
| الحالة | ${provider.status} |
| رمز السكة / البوابة | ${code(provider.railCode)} / ${provider.gatewayCodes.map(code).join(", ")} |
| الأسماء البديلة | ${provider.aliases.map(code).join(", ")} |
| مسار المحاكي | ${code(provider.basePath)} |
| مسار العقد المُصدَّر | ${code(provider.providerBasePath)} |

## أنماط التحصيل

${table(
    ["النمط", "المعنى", "إجراء العميل"],
    modes.map(([mode, meaning, action]) => [mode, meaning, action]),
)}

## إمكانات المزوّد

${manifest.operations
    .map((operation) => `- ${code(operation.id)} (${operation.phase}): ${operation.supported ? "مدعوم" : "غير مدعوم"}`)
    .join("\n")}

## الوثائق المرتبطة

- الإنجليزية: ${link("نظرة عامة", "README.md")} · ${link("المصادقة", "authentication.md")} · ${link("نقاط النهاية", "endpoints.md")} · ${link("الأخطاء", "errors.md")} · ${link("دورة الحياة", "lifecycle.md")}
- العربية: ${arabicDocLinks(manifest)}
`;
}

const ARABIC_MODE_MEANINGS: Record<string, string> = {
    OTP_PULL: "يرسل المزوّد رمز تحقق نصياً ويكتبه العميل في صفحة الدفع.",
    PUSH_APPROVAL: "يرسل المزوّد طلب موافقة إلى تطبيق المحفظة.",
    QR_DISPLAY: "تعرض صفحة الدفع رمز QR ليمسحه تطبيق المحفظة أو البنك.",
    DEEP_LINK: "رابط عميق يفتح تطبيق المزوّد بالمبلغ جاهزاً.",
    PAY_CODE: "رمز دفع قصير يُدخله العميل في تطبيق المزوّد.",
    REDIRECT: "إعادة توجيه المتصفح إلى صفحة المزوّد.",
    EMBEDDED: "إطار أو ودجت مضمّن داخل صفحة الدفع.",
    HYBRID: "عدة طرق دفع فرعية يديرها المزوّد نفسه.",
    MANUAL: "تأكيد يدوي/تشغيلي.",
};
const arabicModeDescription = (mode: string): string =>
    ARABIC_MODE_MEANINGS[mode] ?? "نمط تحصيل يدعمه المزوّد.";

function renderArabicGettingStarted(manifest: ProviderManifest): string {
    const { provider } = manifest;
    const initiate = manifest.endpoints.find((endpoint) => endpoint.operation === "initiate") ?? manifest.endpoints[0];
    const firstProfile = manifest.auth.profiles[0];
    const currencyProfile = manifest.amount.currencyProfile as Json;
    const examplePath = initiate.path.replace(/\{[^}]+\}/g, "DEMO-001");
    const exampleBody =
        (initiate.request.example as Json).body !== undefined
            ? (initiate.request.example as Json).body
            : initiate.request.example;
    return `${GENERATED_NOTICE(manifest)}
# البدء السريع — ${provider.displayName.ar} (${code(provider.code)})

يشرح هذا الدليل كيف تتصل بمحاكي **${provider.displayName.ar}** وتنفّذ أول عملية دفع تجريبية. يعمل المحاكي ضمن مسارين: مسار المحاكي التاريخي ${code(provider.basePath)} ومسار العقد المُصدَّر ${code(provider.providerBasePath)}.

## 1. تجهيز بيانات الاعتماد

أنشئ بيانات اعتماد للمزوّد في المستوى المطلوب (SANDBOX أو LIVE) عبر واجهة التحكم:

- الإصدار: ${code("POST /control/credentials")}
- التدوير: ${code("POST /control/credentials/{credentialId}/rotate")}
- الإلغاء: ${code("POST /control/credentials/{credentialId}/revoke")}

ملفات الاعتماد المطلوبة لهذا المزوّد: ${
        firstProfile?.credentialFields.map((field) => code(field.name ?? "—")).join(", ") || "—"
    }.
نمط المصادقة الأساسي: ${code(firstProfile?.type ?? "NONE")} (${firstProfile?.description ?? "—"}).

## 2. بدء الدفعة

- المسار: ${code(`${initiate.method} ${provider.basePath}${examplePath}`)}
- العملة الافتراضية: ${code(String(currencyProfile.defaultCurrency ?? "LYD"))}
- نمط التحصيل الافتراضي: ${code(manifest.provider.descriptor.collectionModes[0] ?? "—")}

مثال جسم طلب:

${jsonBlock(exampleBody)}

## 3. المتابعة والتأكيد

- أنشئ/تحقق من الدفعة عبر نقطة النهاية المقابلة (انظر ${link("نقاط النهاية", "../endpoints.md")} و${link("دورة الحياة", "../lifecycle.md")}).
- لا يُقبل تغيير المبلغ أو العملة بعد البدء؛ المبلغ يأتي من طلب البدء.
- استخدم رمز التحقق أو الموافقة حسب نمط التحصيل: ${manifest.capabilities.collectionModes.map(code).join(", ")}.
- تحقق من الحالة عبر نقطة ${code("GET /status/{reference}")} أو ما يعادلها لدى المزوّد.

## 4. الاختبارات والبيانات التجريبية

- الحسابات التجريبية وأنماط الفشل في ${link("الاختبار", "../testing.md")}.
- قيم OTP السحرية: ${
        manifest.testing.magicInputs
            .slice(0, 4)
            .map((entry) => code(entry.input))
            .join(", ") || "—"
    }.
- الأخطاء الشائعة ومعانيها في ${link("الأخطاء", "errors.md")}.

## روابط عربية وإنجليزية

- العربية: ${arabicDocLinks(manifest)}
- الإنجليزية: ${link("README", "../README.md")} · ${link("Endpoints", "../endpoints.md")} · ${link("Authentication", "authentication.md")}
`;
}

function renderArabicAuthentication(manifest: ProviderManifest): string {
    const profileSections = manifest.auth.profiles
        .map((profile) => {
            const headers = table(
                ["الترويسة", "الصيغة", "الوصف"],
                profile.headers.map((header) => [
                    code(header.name),
                    header.format ? code(header.format) : "—",
                    header.description ?? "—",
                ]),
            );
            const fields = table(
                ["الحقل", "النوع", "حساس", "الوصف"],
                profile.credentialFields.map((field) => [
                    code(field.name ?? "—"),
                    field.type ?? "string",
                    field.sensitive ? "نعم" : "لا",
                    field.description ?? "—",
                ]),
            );
            const extra: string[] = [];
            if (profile.tokenEndpoint) extra.push("### نقطة الحصول على الرمز", "", jsonBlock(profile.tokenEndpoint));
            if (profile.signature) extra.push("### توقيع الطلب", "", jsonBlock(profile.signature));
            if (profile.mtls) extra.push("### المصادقة المتبادلة mTLS", "", jsonBlock(profile.mtls));
            extra.push("### سياسة التدوير", "", jsonBlock(profile.rotation));
            return `## الملف ${code(profile.id)} — ${code(profile.type)}

- مطلوب: ${profile.required ? "نعم" : "لا"}
- مكان التطبيق: ${code(profile.apply)}
- مرجع الاعتماد: ${code(profile.credentialRef)}
- الوصف: ${profile.description}

### الترويسات

${headers}

### حقول الاعتماد

${fields}

${extra.join("\n\n")}`;
        })
        .join("\n\n");

    return `${GENERATED_NOTICE(manifest)}
# المصادقة — ${manifest.provider.displayName.ar} (${code(manifest.provider.code)})

تُصادق واجهة المزوّد على كل طلب **قبل** أي تعديل على الحالة. أي اعتماد مفقود أو منتهي أو ذو نطاق خاطئ يعيد خطأ ${code("401")} أو ${code("403")} دون أي أثر جانبي.

## ملفات المصادقة

${profileSections}

## إصدار الاعتماد وتدويره وإلغاؤه

- الإصدار: ${code("POST /control/credentials")}
- التدوير: ${code("POST /control/credentials/{credentialId}/rotate")} — يُبطل الاعتماد القديم بعد فترة تداخل قصيرة.
- الإلغاء: ${code("POST /control/credentials/{credentialId}/revoke")}

تُخزَّن الأسرار مجزّأة/مُجزّأة تجزئة أحادية الاتجاه فقط، ولا تُسجَّل قيم الأسرار الخام في السجلات.

## التحقق من الويب هوك الوارد

${jsonBlock(manifest.auth.inboundVerification)}

## الروابط

- العربية: ${arabicDocLinks(manifest)}
- الإنجليزية: ${link("Authentication", "../authentication.md")} · ${link("Endpoints", "../endpoints.md")}
`;
}

function renderArabicErrors(manifest: ProviderManifest): string {
    const envelope = manifest.errors.envelope as Json;
    const catalog = manifest.errors.catalog;
    return `${GENERATED_NOTICE(manifest)}
# الأخطاء — ${manifest.provider.displayName.ar} (${code(manifest.provider.code)})

تستخدم أخطاء المزوّد غلافاً ثابتاً يحمل رمزاً قابلاً للقراءة الآلية ورسالة بشرية، مع مرجع المزوّد عند توفره. لا تُسجَّل الأسرار أو بيانات العملاء الحساسة داخل الأخطاء.

## غلاف الخطأ

${jsonBlock(envelope)}

## كتالوج الأخطاء

${table(
    ["الرمز", "حالة HTTP", "قابل لإعادة المحاولة", "الخطأ المعياري", "التصنيف", "الوصف"],
    catalog.map((entry) => [
        code(entry.code),
        entry.httpStatus,
        entry.retryable ? "نعم" : "لا",
        entry.canonicalError ?? "—",
        entry.classification ?? "—",
        arabicErrorDescription(entry.code, entry.description),
    ]),
)}

## خرائط أخطاء نقاط النهاية

${table(
    ["نقطة النهاية", "رموز الأخطاء"],
    manifest.endpoints.map((endpoint) => [
        code(endpoint.id),
        endpoint.errorMap ? Object.keys(endpoint.errorMap).map(code).join(", ") : "—",
    ]),
)}

تُربط أخطاء المزوّد بالأخطاء المعيارية وفق قواعد الحالة في ${link("دورة الحياة", "../lifecycle.md")}. أخطاء OTP القابلة لإعادة المحاولة لا تفتح قاطع الدائرة، بينما الرفض النهائي وأعطال البوابة تفتحه.

## الروابط

- العربية: ${arabicDocLinks(manifest)}
- الإنجليزية: ${link("Errors", "../errors.md")} · ${link("Authentication", "authentication.md")}
`;
}

/* ------------------------------------------------------------------------------------------ */

export function renderProviderFiles(manifest: ProviderManifest): FileMap {
    const base = `docs/providers/${manifest.provider.code}/${manifest.contractVersion}`;
    const files: FileMap = new Map();
    files.set(`${base}/README.md`, renderReadme(manifest));
    files.set(`${base}/authentication.md`, renderAuthentication(manifest));
    files.set(`${base}/endpoints.md`, renderEndpoints(manifest));
    files.set(`${base}/lifecycle.md`, renderLifecycle(manifest));
    files.set(`${base}/webhooks.md`, renderWebhooks(manifest));
    files.set(`${base}/errors.md`, renderErrors(manifest));
    files.set(`${base}/testing.md`, renderTesting(manifest));
    files.set(`${base}/reconciliation.md`, renderReconciliation(manifest));
    files.set(`${base}/examples.md`, renderExamples(manifest));
    files.set(`${base}/changelog.md`, renderChangelog(manifest));
    files.set(
        `${base}/openapi.json`,
        `${JSON.stringify(renderOpenApi(manifest), null, 2)}\n`,
    );
    files.set(
        `${base}/asyncapi.json`,
        `${JSON.stringify(renderAsyncApi(manifest), null, 2)}\n`,
    );
    // Arabic documentation set (OD-11): overview, quick start, authentication and errors.
    files.set(`${base}/ar/README.md`, renderArabicReadme(manifest));
    files.set(`${base}/ar/getting-started.md`, renderArabicGettingStarted(manifest));
    files.set(`${base}/ar/authentication.md`, renderArabicAuthentication(manifest));
    files.set(`${base}/ar/errors.md`, renderArabicErrors(manifest));
    return files;
}

export function renderIndex(manifests: ProviderManifest[]): string {
    const sorted = [...manifests].sort((left, right) =>
        left.provider.code < right.provider.code ? -1 : left.provider.code > right.provider.code ? 1 : 0,
    );
    const rows = sorted.map((manifest) => {
        const base = providerDocLink(manifest, "README.md");
        return [
            link(code(manifest.provider.code), base),
            manifest.provider.displayName.en,
            manifest.provider.displayName.ar,
            code(manifest.provider.railCode),
            code(manifest.provider.gatewayCodes[0]),
            manifest.capabilities.collectionModes.map(code).join(", "),
            manifest.auth.profiles.map((profile) => profile.type).join(", "),
            `${String(manifest.webhooks.signing.algorithm)} ${String(manifest.webhooks.signing.signatureHeader)}`,
            link("OpenAPI", providerDocLink(manifest, "openapi.json")) +
                " · " +
                link("AsyncAPI", providerDocLink(manifest, "asyncapi.json")),
        ];
    });
    const authTypes = [...new Set(sorted.flatMap((manifest) => manifest.auth.profiles.map((profile) => profile.type)))].sort();
    const modeSet = new Set(sorted.flatMap((manifest) => manifest.capabilities.collectionModes));
    const eventSet = new Set(sorted.flatMap((manifest) => manifest.webhooks.events.map((event) => String(event.name))));
    return `<!-- GENERATED FILE. Source: provider-contracts/*/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# Provider Contracts Index

Generated provider manuals, OpenAPI 3.1 and AsyncAPI 3.0 documents for the ${sorted.length} emulated provider families supported by Fake Rails (\`backend-rs/bins/fake-rails-rs\`). Every provider has a versioned manifest at \`provider-contracts/<provider>/v1/manifest.json\`.

- **Providers:** ${sorted.length}
- **Contract version:** \`v1\`
- **Collection modes covered:** ${[...modeSet].sort().map(code).join(", ")}
- **Auth profile types covered:** ${authTypes.map(code).join(", ")}
- **Webhook event names covered:** ${[...eventSet].sort().map(code).join(", ")}
- **Source of truth:** [\`provider-contracts/\`](../provider-contracts/README.md)

## Generated output policy

Do not hand-edit anything under \`docs/providers/\`. Edit the manifest under \`provider-contracts/\` then run:

\`\`\`bash
bun scripts/provider-contracts/build.ts          # regenerate docs/providers/**
bun scripts/provider-contracts/build.ts --check  # fail if any manifest or generated file drifts
\`\`\`

## Providers

${table(
    ["Provider", "Display name (EN)", "Display name (AR)", "Rail code", "Gateway code", "Collection modes", "Auth", "Webhook signing", "Machine-readable"],
    rows,
)}

## Documentation set per provider

Each provider directory contains:

- \`README.md\` — overview, aliases, capabilities, operations, endpoints, quick facts
- \`authentication.md\` — auth profiles, request example, inbound verification, rotation
- \`endpoints.md\` — endpoint catalogue, schemas, status maps, error maps, hosted/SDK surfaces
- \`lifecycle.md\` — canonical FSM, transitions, wire status map, holds/refunds
- \`webhooks.md\` — envelope, signing, correlation, events, retry/ack, channels
- \`errors.md\` — error envelope, catalogue and per-endpoint error maps
- \`testing.md\` — test accounts/personas, scenarios, magic inputs, chaos modes
- \`reconciliation.md\` — settlement statements, columns, CSV rules, clearing
- \`examples.md\` — request/response and webhook examples
- \`changelog.md\` — released contract version history
- \`openapi.json\` — OpenAPI 3.1.0 specification
- \`asyncapi.json\` — AsyncAPI 3.0.0 webhook specification
- \`ar/README.md\`, \`ar/getting-started.md\`, \`ar/authentication.md\`, \`ar/errors.md\` — Arabic overview, quick start, authentication and errors (OD-11)
`;
}

export function renderAll(manifests: ProviderManifest[]): FileMap {
    const files: FileMap = new Map();
    for (const manifest of manifests) {
        for (const [path, content] of renderProviderFiles(manifest)) {
            files.set(path, content);
        }
    }
    files.set("docs/providers/INDEX.md", renderIndex(manifests));
    return files;
}
