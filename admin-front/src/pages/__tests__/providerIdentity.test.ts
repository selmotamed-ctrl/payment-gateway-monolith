import { describe, expect, it } from "vitest";
import {
    buildCredentialSetCreatePayload,
    buildGatewayAuthPayload,
    buildGatewayCreatePayload,
    buildRouteCreatePayload,
    buildRoutePatchPayload,
    credentialIsolationErrors,
    defaultProviderClassForPlane,
    formatProviderClassValue,
    gatewayProviderIdentity,
    parseProviderClassValue,
    providerClassSelectOptions,
    providerClassificationPayload,
    providerIdentityInputFrom,
    providerValidationMessageKey,
    routeEnvironmentForClassification,
    routeEnvironmentPlane,
    validateAdminProviderClassification,
    validateRouteProviderSelection,
} from "@/utils/providerIdentity";

describe("admin provider classification helpers", () => {
    it("offers legal provider classes per execution plane", () => {
        expect(providerClassSelectOptions("SANDBOX").map((entry) => entry.badgeKey)).toEqual([
            "emulated",
            "official-sandbox",
        ]);
        expect(providerClassSelectOptions("LIVE").map((entry) => entry.badgeKey)).toEqual(["official-live"]);
        expect(providerClassSelectOptions("LIVE", { testingServer: true }).map((entry) => entry.badgeKey)).toEqual([
            "emulated",
            "official-live",
        ]);
        expect(
            providerClassSelectOptions("LIVE", { testingServer: true, allowOfficialSandboxOnLive: true }).map(
                (entry) => entry.badgeKey,
            ),
        ).toEqual(["emulated", "official-sandbox", "official-live"]);
        expect(providerClassSelectOptions("UNKNOWN")).toEqual([]);
    });

    it("encodes and decodes a provider class value", () => {
        expect(formatProviderClassValue({ providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "SANDBOX" })).toBe(
            "OFFICIAL_PROVIDER|SANDBOX",
        );
        expect(parseProviderClassValue("EMULATED_FAKE_RAILS|EMULATOR")).toEqual({
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
        });
        expect(parseProviderClassValue("")).toEqual({ providerSource: "", providerEnvironment: "" });
        expect(defaultProviderClassForPlane("SANDBOX")).toEqual({
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
        });
        expect(defaultProviderClassForPlane("LIVE")).toEqual({
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "PRODUCTION",
        });
    });

    it("rejects illegal pairs and forbidden plane classes with actionable messages", () => {
        expect(
            validateAdminProviderClassification(
                { providerSource: "EMULATED_FAKE_RAILS", providerEnvironment: "EMULATOR" },
                "LIVE",
            ),
        ).toEqual(["PROVIDER_CLASS_FORBIDDEN_ON_PLANE"]);
        expect(
            validateAdminProviderClassification(
                { providerSource: "EMULATED_FAKE_RAILS", providerEnvironment: "PRODUCTION" },
                "SANDBOX",
            ),
        ).toEqual(["PROVIDER_CLASS_ILLEGAL_PAIR"]);
        expect(validateAdminProviderClassification({ providerSource: "", providerEnvironment: "" }, "SANDBOX")).toEqual([
            "PROVIDER_SOURCE_REQUIRED",
            "PROVIDER_ENVIRONMENT_REQUIRED",
        ]);
        expect(
            validateAdminProviderClassification(
                { providerSource: "EMULATED_FAKE_RAILS", providerEnvironment: "EMULATOR" },
                "LIVE",
                { testingServer: true },
            ),
        ).toEqual([]);
        expect(providerValidationMessageKey("PROVIDER_CLASS_FORBIDDEN_ON_PLANE")).toBe(
            "This provider class is not allowed on the current execution plane",
        );
    });

    it("builds the gateway create payload with explicit classification only", () => {
        const payload = buildGatewayCreatePayload(
            {
                ...defaultProviderClassForPlane("SANDBOX"),
                code: " SADAD_EMU ",
                name: "Sadad Emulator",
                operator: "",
                kind: "DIRECT",
                country: "ly",
                riskClass: "NORMAL",
            },
            "SANDBOX",
        );
        expect(payload).toEqual({
            code: "sadad_emu",
            name: "Sadad Emulator",
            operator: "Sadad Emulator",
            kind: "DIRECT",
            country: "LY",
            riskClass: "NORMAL",
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
        });
        expect(() =>
            buildGatewayCreatePayload(
                {
                    code: "x",
                    name: "X",
                    operator: "X",
                    kind: "DIRECT",
                    country: "LY",
                    riskClass: "NORMAL",
                    providerSource: "EMULATED_FAKE_RAILS",
                    providerEnvironment: "EMULATOR",
                },
                "LIVE",
            ),
        ).toThrow("This provider class is not allowed on the current execution plane");
        expect(providerClassificationPayload({ providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "PRODUCTION" })).toEqual({
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "PRODUCTION",
        });
        expect(providerClassificationPayload({ providerSource: "", providerEnvironment: "" })).toEqual({});
    });

    it("never invents a provider identity from missing API fields", () => {
        expect(providerIdentityInputFrom({ code: "sadad", name: "Sadad" })).toBeNull();
        expect(providerIdentityInputFrom({ providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "SANDBOX" })).toMatchObject({
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "SANDBOX",
        });
        const input = gatewayProviderIdentity({
            name: "Sadad",
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
            executionPlane: "SANDBOX",
        });
        expect(input).toMatchObject({
            family: "Sadad",
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
            executionPlane: "SANDBOX",
        });
    });
});

describe("admin gateway auth and credential payloads", () => {
    const auth = {
        method: "API_KEY",
        username: "merchant",
        keyRef: "secret_ref",
        tokenUrl: "",
        clientIdRef: "",
        clientSecretRef: "",
        extraHeaders: [{ key: "X-Key", value: "v" }],
    };

    it("keeps provider classification off the per-environment auth document", () => {
        const sandbox = buildGatewayAuthPayload("SANDBOX", auth, {
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
        });
        const live = buildGatewayAuthPayload("LIVE", auth, {
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "PRODUCTION",
        });
        expect(sandbox.env).toBe("SANDBOX");
        expect(live.env).toBe("LIVE");
        expect(sandbox).not.toHaveProperty("providerEnvironment");
        expect(live).not.toHaveProperty("providerEnvironment");
        expect((sandbox.settings as Record<string, unknown>).keyRef).toBe("secret_ref");
        expect((sandbox.settings as Record<string, unknown>).extraHeaders).toEqual([{ key: "X-Key", value: "v" }]);
    });

    it("rejects a LIVE secret reused in the SANDBOX environment", () => {
        expect(
            credentialIsolationErrors([
                { env: "LIVE", secret: "same-secret" },
                { env: "SANDBOX", secret: "same-secret" },
            ]),
        ).toEqual(["SECRET_REUSED_ACROSS_ENVIRONMENTS"]);
        expect(
            credentialIsolationErrors([
                { env: "LIVE", secretRef: "vault:live-key" },
                { env: "SANDBOX", secretRef: "vault:sandbox-key" },
            ]),
        ).toEqual([]);
    });

    it("builds the credential set payload with classification and owner checks", () => {
        const payload = buildCredentialSetCreatePayload(
            {
                gatewayCode: "sadad",
                env: "SANDBOX",
                ownerType: "PLATFORM",
                settlementTarget: "PLATFORM_CLEARING",
                providerSource: "EMULATED_FAKE_RAILS",
                providerEnvironment: "EMULATOR",
            },
            [{ key: "apiKey", type: "HEADER", value: "secret", isSecret: true }],
        );
        expect(payload).toMatchObject({
            gatewayCode: "sadad",
            env: "SANDBOX",
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
            entries: [{ key: "apiKey", type: "HEADER", value: "secret", isSecret: true }],
        });
        expect(() =>
            buildCredentialSetCreatePayload(
                { gatewayCode: "sadad", env: "LIVE", ownerType: "MERCHANT", settlementTarget: "MERCHANT_DIRECT" },
                [{ key: "apiKey", type: "HEADER", value: "secret", isSecret: true }],
            ),
        ).toThrow("Choose the owning merchant for a merchant credential set");
    });
});

describe("admin route provider helpers", () => {
    it("maps route environments to execution planes without guessing", () => {
        expect(routeEnvironmentPlane("sandbox")).toBe("SANDBOX");
        expect(routeEnvironmentPlane("test")).toBe("SANDBOX");
        expect(routeEnvironmentPlane("uat")).toBe("SANDBOX");
        expect(routeEnvironmentPlane("live")).toBe("LIVE");
        expect(routeEnvironmentPlane("other")).toBe("UNKNOWN");
        expect(
            routeEnvironmentForClassification(
                { providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "PRODUCTION" },
                "LIVE",
            ),
        ).toBe("live");
        expect(
            routeEnvironmentForClassification(
                { providerSource: "EMULATED_FAKE_RAILS", providerEnvironment: "EMULATOR" },
                "SANDBOX",
            ),
        ).toBe("sandbox");
        expect(
            routeEnvironmentForClassification(
                { providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "SANDBOX" },
                "LIVE",
            ),
        ).toBe("live");
    });

    it("rejects route classifications that contradict the environment or gateway", () => {
        expect(
            validateRouteProviderSelection({
                environment: "live",
                providerSource: "EMULATED_FAKE_RAILS",
                providerEnvironment: "EMULATOR",
            }),
        ).toContain("PROVIDER_CLASS_FORBIDDEN_ON_PLANE");
        expect(
            validateRouteProviderSelection(
                {
                    environment: "live",
                    providerSource: "EMULATED_FAKE_RAILS",
                    providerEnvironment: "EMULATOR",
                },
                "LIVE",
                { testingServer: true },
            ),
        ).toEqual([]);
        expect(
            validateRouteProviderSelection({
                environment: "sandbox",
                providerSource: "OFFICIAL_PROVIDER",
                providerEnvironment: "PRODUCTION",
            }),
        ).toContain("PROVIDER_CLASS_FORBIDDEN_ON_PLANE");
        expect(
            validateRouteProviderSelection({
                environment: "sandbox",
                providerSource: "OFFICIAL_PROVIDER",
                providerEnvironment: "SANDBOX",
                gatewayProviderSource: "EMULATED_FAKE_RAILS",
                gatewayProviderEnvironment: "EMULATOR",
            }),
        ).toContain("ROUTE_ENVIRONMENT_MISMATCH");
        expect(
            validateRouteProviderSelection({
                environment: "sandbox",
                providerSource: "OFFICIAL_PROVIDER",
                providerEnvironment: "SANDBOX",
                gatewayProviderSource: "OFFICIAL_PROVIDER",
                gatewayProviderEnvironment: "SANDBOX",
            }),
        ).toEqual([]);
    });

    it("builds route create and patch payloads with the selected classification", () => {
        const created = buildRouteCreatePayload({
            railId: "rail-1",
            gatewayId: "gw-1",
            environment: "sandbox",
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "SANDBOX",
            priority: 10,
            limitAmount: "5000.0000",
        });
        expect(created).toEqual({
            railId: "rail-1",
            gatewayId: "gw-1",
            credentialPolicy: "PLATFORM",
            environment: "sandbox",
            priority: 10,
            limitAmount: "5000.0000",
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "SANDBOX",
        });
        expect(() =>
            buildRouteCreatePayload({
                railId: "rail-1",
                gatewayId: "gw-1",
                environment: "live",
                providerSource: "EMULATED_FAKE_RAILS",
                providerEnvironment: "EMULATOR",
                priority: 0,
            }),
        ).toThrow("This provider class is not allowed on the current execution plane");

        const patched = buildRoutePatchPayload(
            {
                priority: 5,
                weight: 20,
                minAmount: "1.0000",
                status: "ACTIVE",
                environment: "sandbox",
                providerSource: "OFFICIAL_PROVIDER",
                providerEnvironment: "SANDBOX",
            },
            { costModel: { model: "FLAT" }, checklist: ["PRIORITY_WEIGHT_REVIEWED"] },
        );
        expect(patched).toMatchObject({
            priority: 5,
            weight: 20,
            minAmount: "1.0000",
            environment: "sandbox",
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "SANDBOX",
            costModel: { model: "FLAT" },
            checklist: ["PRIORITY_WEIGHT_REVIEWED"],
        });
        expect(patched).not.toHaveProperty("status");
    });
});
