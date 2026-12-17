import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";
import {
    loadBlueprintCoverage,
    loadRuntimeDescriptors,
} from "../../scripts/provider-contracts/catalog";
import { renderAll } from "../../scripts/provider-contracts/render";
import {
    validateManifest,
    validateManifestSet,
} from "../../scripts/provider-contracts/validate";

const ROOT = resolve(import.meta.dirname, "..", "..");
const CONTRACTS_DIR = join(ROOT, "provider-contracts");
const DOCS_DIR = join(ROOT, "docs/providers");
const BUILD_SCRIPT = join(ROOT, "scripts/provider-contracts/build.ts");

const REQUIRED_OPERATIONS = [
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

const REQUIRED_DOC_FILES = [
    "README.md",
    "authentication.md",
    "endpoints.md",
    "lifecycle.md",
    "webhooks.md",
    "errors.md",
    "testing.md",
    "reconciliation.md",
    "examples.md",
    "changelog.md",
    "openapi.json",
    "asyncapi.json",
];

const readJson = <T>(path: string): T => JSON.parse(readFileSync(path, "utf8")) as T;

interface LoadedManifest {
    code: string;
    version: string;
    relativePath: string;
    manifest: any;
}

function loadManifests(): LoadedManifest[] {
    const entries = readdirSync(CONTRACTS_DIR, { withFileTypes: true })
        .filter((entry) => entry.isDirectory() && entry.name !== "schema" && !entry.name.startsWith("."))
        .map((entry) => entry.name)
        .sort();
    const output: LoadedManifest[] = [];
    for (const code of entries) {
        const versionDirs = readdirSync(join(CONTRACTS_DIR, code), { withFileTypes: true })
            .filter((entry) => entry.isDirectory() && /^v\d+$/.test(entry.name))
            .map((entry) => entry.name)
            .sort();
        for (const version of versionDirs) {
            const relativePath = `provider-contracts/${code}/${version}/manifest.json`;
            const absolute = join(ROOT, relativePath);
            expect(existsSync(absolute), `${relativePath} must exist`).toBe(true);
            output.push({ code, version, relativePath, manifest: readJson(absolute) });
        }
    }
    return output;
}

const loaded = loadManifests();
const manifests = loaded.map((entry) => entry.manifest);

function mutate<T>(value: T, change: (copy: T) => void): T {
    const copy = structuredClone(value);
    change(copy);
    return copy;
}

describe("provider contracts and generated documentation", () => {
    test("covers every Fake Rails runtime descriptor and production blueprint gateway", () => {
        const { descriptors } = loadRuntimeDescriptors(ROOT);
        expect(descriptors).toHaveLength(20);
        expect(loaded).toHaveLength(20);

        const codes = new Set(loaded.map((entry) => entry.code));
        expect(codes.size).toBe(20);
        expect(new Set(descriptors.map((descriptor) => descriptor.gatewayCode))).toEqual(codes);

        for (const descriptor of descriptors) {
            const matches = loaded.filter((entry) => {
                const provider = entry.manifest.provider;
                return (
                    provider.code === descriptor.gatewayCode ||
                    provider.gatewayCodes.includes(descriptor.gatewayCode) ||
                    provider.railCode === descriptor.railCode
                );
            });
            expect(matches, `descriptor ${descriptor.gatewayCode}/${descriptor.railCode}`).toHaveLength(1);
            const entry = matches[0];
            const provider = entry.manifest.provider;
            expect(provider.code).toBe(descriptor.gatewayCode);
            expect(provider.railCode).toBe(descriptor.railCode);
            expect(provider.gatewayCodes).toContain(descriptor.gatewayCode);
            expect(provider.aliases).toEqual(expect.arrayContaining(descriptor.aliases));
            expect(entry.manifest.capabilities.collectionModes).toEqual(
                expect.arrayContaining(descriptor.collectionModes),
            );
            expect(provider.descriptor.defaultOtp).toBe(descriptor.defaultOtp);
            expect(provider.descriptor.otpLength).toBe(descriptor.otpLength);
        }

        const blueprints = loadBlueprintCoverage(ROOT);
        expect(blueprints.length).toBeGreaterThanOrEqual(13);
        for (const blueprint of blueprints) {
            const entry = loaded.find((candidate) =>
                candidate.manifest.provider.gatewayCodes.includes(blueprint.gatewayCode),
            );
            expect(entry, `blueprint gateway ${blueprint.gatewayCode}`).toBeDefined();
            const { provider, capabilities } = entry!.manifest;
            expect(provider.blueprintKeys).toContain(blueprint.blueprintKey);
            if (blueprint.blueprintRailCode) {
                expect(provider.blueprintRailCode).toBe(blueprint.blueprintRailCode);
            }
            expect(provider.kind).toBe(blueprint.kind);
            for (const mode of [...blueprint.railModes, ...blueprint.railSubModes]) {
                expect(capabilities.collectionModes).toContain(mode);
            }
        }
    });

    test("every manifest validates and malformed manifests are rejected", () => {
        const { descriptors } = loadRuntimeDescriptors(ROOT);
        const blueprints = loadBlueprintCoverage(ROOT);
        const files = loaded.map((entry) => ({
            code: entry.code,
            contractVersion: entry.version,
            relativePath: entry.relativePath,
            manifest: entry.manifest,
        }));
        const setIssues = validateManifestSet(files, descriptors, blueprints);
        expect(setIssues).toEqual([]);

        for (const entry of loaded) {
            const issues = validateManifest(entry.manifest, {
                expectedCode: entry.code,
                expectedContractVersion: entry.version,
            });
            expect(issues, `${entry.relativePath} must validate`).toEqual([]);
        }

        const sample = manifests[0];
        expect(validateManifest(mutate(sample, (copy) => (copy.schemaVersion = "2.0")))).not.toEqual([]);
        expect(
            validateManifest(
                mutate(sample, (copy) => {
                    copy.operations = copy.operations.filter(
                        (operation: any) => operation.id !== "refund_partial",
                    );
                }),
            ),
        ).toEqual(expect.arrayContaining([expect.stringContaining("missing required operation 'refund_partial'")]));
        expect(
            validateManifest(
                mutate(sample, (copy) => {
                    copy.endpoints[0].operation = "unknown_operation";
                }),
            ),
        ).not.toEqual([]);

        const schema = readJson<any>(join(ROOT, "provider-contracts/schema/provider-manifest.schema.json"));
        expect(schema.$schema).toContain("json-schema.org/draft/2020-12/schema");
        expect(new Set(schema.required)).toEqual(
            new Set([
                "schemaVersion",
                "contractVersion",
                "provider",
                "capabilities",
                "operations",
                "auth",
                "amount",
                "lifecycle",
                "endpoints",
                "webhooks",
                "hosted",
                "testing",
                "examples",
                "reconciliation",
                "errors",
                "changelog",
            ]),
        );
        for (const key of schema.required) {
            expect(schema.properties[key], `schema property ${key}`).toBeDefined();
        }
    });

    test("every manifest contains complete capabilities, auth, endpoint and webhook contracts", () => {
        for (const manifest of manifests) {
            const code = manifest.provider.code;
            expect(manifest.schemaVersion).toBe("1.0");
            expect(manifest.contractVersion).toBe("v1");
            expect(manifest.provider.family).toBe(code);
            expect(manifest.provider.displayName.en.length).toBeGreaterThan(0);
            expect(manifest.provider.displayName.ar.length).toBeGreaterThan(0);
            expect(manifest.provider.aliases.length).toBeGreaterThan(0);

            // Capabilities and all 12 lifecycle operations.
            expect(manifest.capabilities.collectionModes.length).toBeGreaterThan(0);
            expect(manifest.capabilities.collectionModeDetails.length).toBe(
                manifest.capabilities.collectionModes.length,
            );
            for (const operationId of REQUIRED_OPERATIONS) {
                expect(
                    typeof manifest.capabilities.operations[operationId],
                    `${code} capabilities.operations.${operationId}`,
                ).toBe("boolean");
            }
            expect(manifest.operations.map((operation: any) => operation.id).sort()).toEqual(
                [...REQUIRED_OPERATIONS].sort(),
            );
            const endpointIds = new Set(manifest.endpoints.map((endpoint: any) => endpoint.id));
            for (const operation of manifest.operations) {
                expect(operation.supported, `${code} ${operation.id}.supported`).toBe(true);
                expect(operation.endpointIds.length, `${code} ${operation.id}.endpointIds`).toBeGreaterThan(0);
                for (const endpointId of operation.endpointIds) {
                    expect(endpointIds.has(endpointId), `${code} ${operation.id} -> ${endpointId}`).toBe(true);
                }
            }

            // Auth profiles.
            expect(manifest.auth.profiles.length).toBeGreaterThan(0);
            const authIds = new Set<string>();
            for (const profile of manifest.auth.profiles) {
                expect(profile.id).toBeTruthy();
                expect(authIds.has(profile.id)).toBe(false);
                authIds.add(profile.id);
                expect(profile.type).toBeTruthy();
                expect(profile.headers.length).toBeGreaterThanOrEqual(0);
                expect(profile.credentialFields.length).toBeGreaterThan(0);
                expect(profile.credentialRef).toBeTruthy();
                expect(profile.rotation.rotate).toBeTruthy();
                if (profile.type === "TOKEN_ENDPOINT") {
                    expect(profile.tokenEndpoint.path).toMatch(/^\//);
                }
            }
            expect(manifest.auth.inboundVerification.algorithm).toBeTruthy();
            expect(manifest.auth.inboundVerification.signatureHeader).toBeTruthy();

            // Amount/currency profile.
            expect(manifest.amount.currencyProfile.defaultCurrency).toBe("LYD");
            expect(manifest.amount.currencyProfile.supportedCurrencies).toContain("LYD");
            expect(manifest.amount.currencyProfile.amountScale).toBeGreaterThan(0);
            expect(manifest.amount.currencyProfile.rounding).toBeTruthy();
            expect(manifest.amount.currencyProfile.wireFormat).toBeTruthy();
            expect(manifest.amount.currencyProfile.minAmount).toBeTruthy();
            expect(manifest.amount.currencyProfile.maxAmount).toBeTruthy();
            expect(manifest.amount.referenceFormat.pattern).toBeTruthy();

            // Endpoints.
            expect(manifest.endpoints.length).toBeGreaterThanOrEqual(10);
            const routeKeys = new Set<string>();
            const ids = new Set<string>();
            for (const endpoint of manifest.endpoints) {
                expect(ids.has(endpoint.id), `${code} duplicate endpoint ${endpoint.id}`).toBe(false);
                ids.add(endpoint.id);
                expect(endpoint.method).toMatch(/^[A-Z]+$/);
                expect(endpoint.path).toMatch(/^\//);
                const routeKey = `${endpoint.method} ${endpoint.path}`;
                expect(routeKeys.has(routeKey), `${code} duplicate route ${routeKey}`).toBe(false);
                routeKeys.add(routeKey);
                expect(endpoint.contentTypes.length).toBeGreaterThan(0);
                expect(authIds.has(endpoint.auth), `${code} ${endpoint.id} auth ${endpoint.auth}`).toBe(true);
                expect(endpoint.idempotency.supported).toBeTypeOf("boolean");
                expect(endpoint.request.fields).toBeTypeOf("object");
                expect(endpoint.request.example).toBeTypeOf("object");
                expect(endpoint.response.status).toBe(200);
                expect(endpoint.response.contentType).toBeTruthy();
                expect(endpoint.response.fields).toBeTypeOf("object");
                expect(endpoint.response.example).toBeDefined();
                expect(Object.keys(endpoint.statusMap).length).toBeGreaterThan(0);
                expect(Object.keys(endpoint.errorMap).length).toBeGreaterThan(0);
                for (const [errorCode, mapping] of Object.entries<any>(endpoint.errorMap)) {
                    expect(errorCode.length).toBeGreaterThan(0);
                    expect(typeof mapping.httpStatus).toBe("number");
                    expect(typeof mapping.retryable).toBe("boolean");
                }
            }
            for (const endpointId of ["credential_check", "pre_initiate", "refund", "statement"]) {
                expect(ids.has(endpointId), `${code} must expose ${endpointId}`).toBe(true);
            }

            // Lifecycle FSM + wire statuses.
            expect(manifest.lifecycle.states).toEqual(
                expect.arrayContaining([
                    "INITIATED",
                    "AWAITING_CUSTOMER",
                    "AUTHORIZED",
                    "CAPTURED",
                    "REFUNDED",
                    "DECLINED",
                    "CANCELLED",
                ]),
            );
            expect(manifest.lifecycle.states).toContain(manifest.lifecycle.initialState);
            expect(manifest.lifecycle.transitions.length).toBeGreaterThanOrEqual(10);
            for (const transition of manifest.lifecycle.transitions) {
                expect(manifest.lifecycle.states).toContain(transition.from);
                expect(manifest.lifecycle.states).toContain(transition.to);
            }
            expect(Object.keys(manifest.lifecycle.wireStatuses).length).toBeGreaterThan(0);
            for (const state of Object.values(manifest.lifecycle.wireStatuses)) {
                expect(manifest.lifecycle.states).toContain(state);
            }
            expect(manifest.lifecycle.statusMappings.length).toBeGreaterThan(0);

            // Webhook envelope/signing/correlation/events.
            expect(manifest.webhooks.envelope.contentType).toBe("application/json");
            expect(manifest.webhooks.envelope.eventField).toBe("event");
            expect(manifest.webhooks.envelope.correlationFields.length).toBeGreaterThan(0);
            expect(manifest.webhooks.signing.algorithm).toBeTruthy();
            expect(manifest.webhooks.signing.canonicalizationMode).toBeTruthy();
            expect(manifest.webhooks.signing.signatureHeader).toBeTruthy();
            expect(manifest.webhooks.signing.outputEncoding).toBeTruthy();
            expect(manifest.webhooks.signing.secretEncoding).toBeTruthy();
            expect(manifest.webhooks.correlation.referenceField).toBeTruthy();
            expect(manifest.webhooks.correlation.providerReferenceField).toBeTruthy();
            expect(manifest.webhooks.events.length).toBeGreaterThan(0);
            const eventNames = new Set(manifest.webhooks.events.map((event: any) => event.name));
            for (const eventName of ["payment.paid", "payment.refunded", "payment.failed"]) {
                expect(eventNames.has(eventName), `${code} webhook event ${eventName}`).toBe(true);
            }
            for (const event of manifest.webhooks.events) {
                expect(event.description).toBeTruthy();
                expect(event.canonicalStatus).toBeTruthy();
            }
            expect(manifest.webhooks.retry.maxAttempts).toBeGreaterThan(0);
            expect(manifest.webhooks.acknowledgement.status).toBe(200);

            // Hosted / redirect / embedded / QR / SDK surfaces.
            for (const surface of [
                "hostedCheckout",
                "redirect",
                "embedded",
                "qr",
                "deepLink",
                "pushApproval",
                "payCode",
                "sdk",
            ]) {
                expect(manifest.hosted[surface], `${code} hosted.${surface}`).toBeTypeOf("object");
                if (surface !== "hostedCheckout") {
                    expect(manifest.hosted[surface].supported).toBeTypeOf("boolean");
                }
            }
            expect(manifest.hosted.sdk.discoveryPath).toBe("/sdk");

            // Testing fixtures, examples, reconciliation, errors, changelog.
            expect(manifest.testing.accounts.length).toBeGreaterThanOrEqual(5);
            for (const account of manifest.testing.accounts) {
                expect(account.holderName).toBeTruthy();
                expect(account.identifier).toBeTruthy();
                expect(account.status).toBeTruthy();
                expect(account.availableBalanceLyd).toBeTruthy();
            }
            expect(manifest.testing.scenarios.length).toBeGreaterThanOrEqual(5);
            expect(manifest.testing.magicInputs.length).toBeGreaterThanOrEqual(10);
            expect(manifest.testing.chaosModes.length).toBeGreaterThanOrEqual(10);
            expect(manifest.examples.length).toBeGreaterThanOrEqual(5);
            expect(manifest.reconciliation.statement.endpointId).toBe("statement");
            expect(manifest.reconciliation.statement.formats).toEqual(
                expect.arrayContaining(["csv", "json", "xlsx"]),
            );
            expect(manifest.reconciliation.statement.csvColumns).toEqual(
                expect.arrayContaining([
                    "provider_reference",
                    "our_reference",
                    "amount",
                    "fee",
                    "currency",
                    "status",
                    "settled_at",
                ]),
            );
            expect(manifest.reconciliation.clearing.poolScope).toBeTruthy();
            expect(manifest.errors.catalog.length).toBeGreaterThan(15);
            const catalogCodes = new Set(manifest.errors.catalog.map((entry: any) => entry.code));
            for (const endpoint of manifest.endpoints) {
                for (const errorCode of Object.keys(endpoint.errorMap)) {
                    expect(catalogCodes.has(errorCode), `${code} error ${errorCode} missing from catalog`).toBe(true);
                }
            }
            expect(manifest.changelog.length).toBeGreaterThan(0);
            expect(manifest.changelog[0].version).toBe("v1");
        }
    });

    test("generated docs, OpenAPI 3.1, AsyncAPI 3.0 and the summary index are current and deterministic", () => {
        const expected = renderAll(manifests);
        expect(expected.size).toBe(20 * 12 + 1);
        const expectedAgain = renderAll(manifests);
        expect([...expected.keys()]).toEqual([...expectedAgain.keys()]);
        for (const [path, content] of expected) {
            expect(expectedAgain.get(path)).toBe(content);
        }

        for (const manifest of manifests) {
            const code = manifest.provider.code;
            const base = `docs/providers/${code}/v1`;
            for (const file of REQUIRED_DOC_FILES) {
                const path = `${base}/${file}`;
                expect(expected.has(path), `generated map missing ${path}`).toBe(true);
                expect(existsSync(join(ROOT, path)), `${path} must exist on disk`).toBe(true);
                expect(readFileSync(join(ROOT, path), "utf8")).toBe(expected.get(path));
            }

            const readme = readFileSync(join(ROOT, base, "README.md"), "utf8");
            expect(readme).toContain(manifest.provider.displayName.en);
            expect(readme).toContain(manifest.provider.displayName.ar);
            expect(readme).toContain("GENERATED FILE");
            for (const operation of REQUIRED_OPERATIONS) {
                expect(readme).toContain(operation);
            }

            const endpointsDoc = readFileSync(join(ROOT, base, "endpoints.md"), "utf8");
            for (const endpoint of manifest.endpoints) {
                expect(endpointsDoc).toContain(`### ${endpoint.id} — \`${endpoint.method} ${endpoint.path}\``);
            }

            const webhooksDoc = readFileSync(join(ROOT, base, "webhooks.md"), "utf8");
            expect(webhooksDoc).toContain(String(manifest.webhooks.signing.signatureHeader));
            for (const event of manifest.webhooks.events) {
                expect(webhooksDoc).toContain(event.name);
            }

            const testingDoc = readFileSync(join(ROOT, base, "testing.md"), "utf8");
            for (const account of manifest.testing.accounts) {
                expect(testingDoc).toContain(account.identifier);
            }

            const openapi = readJson<any>(join(ROOT, base, "openapi.json"));
            expect(openapi.openapi).toBe("3.1.0");
            expect(openapi.info.version).toBe("v1");
            expect(openapi.info["x-provider-code"]).toBe(code);
            expect(openapi.servers.length).toBeGreaterThanOrEqual(1);
            expect(Object.keys(openapi.components.schemas).length).toBeGreaterThan(0);
            expect(Object.keys(openapi.components.securitySchemes).length).toBeGreaterThan(0);
            for (const endpoint of manifest.endpoints) {
                const pathItem = openapi.paths[endpoint.path];
                expect(pathItem, `${code} openapi missing path ${endpoint.path}`).toBeDefined();
                const operation = pathItem[endpoint.method.toLowerCase()];
                expect(operation, `${code} openapi missing ${endpoint.method} ${endpoint.path}`).toBeDefined();
                expect(operation.operationId).toBeTruthy();
                expect(operation["x-phase"]).toBe(endpoint.phase);
                expect(operation.responses["200"]).toBeDefined();
                expect(operation["x-status-map"]).toEqual(endpoint.statusMap);
                expect(operation["x-error-map"]).toEqual(endpoint.errorMap);
            }
            expect(Object.keys(openapi.paths).length).toBe(manifest.endpoints.length);

            const asyncapi = readJson<any>(join(ROOT, base, "asyncapi.json"));
            expect(asyncapi.asyncapi).toBe("3.0.0");
            expect(asyncapi.info.version).toBe("v1");
            expect(asyncapi.info["x-provider-code"]).toBe(code);
            expect(Object.keys(asyncapi.channels).length).toBe(manifest.webhooks.events.length);
            expect(Object.keys(asyncapi.operations).length).toBe(manifest.webhooks.events.length);
            expect(Object.keys(asyncapi.components.messages).length).toBe(manifest.webhooks.events.length);
            expect(asyncapi.components.schemas.WebhookEnvelope).toBeDefined();
            expect(asyncapi["x-signing"]).toEqual(manifest.webhooks.signing);
            expect(asyncapi["x-correlation"]).toEqual(manifest.webhooks.correlation);
            for (const message of Object.values<any>(asyncapi.components.messages)) {
                expect(message.contentType).toBe("application/json");
                expect(message.name).toBeTruthy();
                expect(message.headers.properties[manifest.webhooks.signing.signatureHeader]).toBeDefined();
                const ref = message.payload?.$ref as string;
                expect(ref).toMatch(/^#\/components\/schemas\//);
                const schemaName = ref.split("/").at(-1)!;
                expect(asyncapi.components.schemas[schemaName], `missing schema ${schemaName}`).toBeDefined();
            }
            // AsyncAPI references must resolve inside the document.
            for (const channel of Object.values<any>(asyncapi.channels)) {
                for (const messageRef of Object.values<any>(channel.messages)) {
                    const key = String(messageRef.$ref).split("/").at(-1)!;
                    expect(asyncapi.components.messages[key]).toBeDefined();
                }
            }
            for (const operation of Object.values<any>(asyncapi.operations)) {
                const channelKey = String(operation.channel.$ref).split("/").at(-1)!;
                expect(asyncapi.channels[channelKey]).toBeDefined();
            }
        }

        const index = readFileSync(join(DOCS_DIR, "INDEX.md"), "utf8");
        expect(index).toContain("Provider Contracts Index");
        expect(index).toContain("Providers:** 20");
        for (const manifest of manifests) {
            expect(index).toContain(`[\`${manifest.provider.code}\`](${manifest.provider.code}/v1/README.md)`);
            expect(index).toContain(manifest.provider.displayName.en);
            expect(index).toContain(manifest.provider.displayName.ar);
        }

        const run = spawnSync("bun", [BUILD_SCRIPT, "--check"], {
            cwd: ROOT,
            encoding: "utf8",
            timeout: 60000,
        });
        expect(run.status, run.stderr).toBe(0);
        expect(run.stdout).toContain("[provider-contracts] ok: 20 manifests");
        expect(run.stdout).toContain(`${expected.size} generated files up to date`);
    });
});
