import { afterEach, describe, expect, it, vi } from "vitest";

import { isSandboxEnabled } from "@/constants/env";

afterEach(() => {
    vi.unstubAllGlobals();
});

describe("isSandboxEnabled", () => {
    it("fails closed when the deployment did not publish a runtime flag", () => {
        vi.stubGlobal("window", {});
        expect(isSandboxEnabled()).toBe(false);
    });

    it("hides the Sandbox when the deployment says it is disabled", () => {
        vi.stubGlobal("window", { __PG_RUNTIME_CONFIG__: { sandboxEnabled: false } });
        expect(isSandboxEnabled()).toBe(false);
    });

    it("shows the Sandbox only when the deployment provisioned it", () => {
        vi.stubGlobal("window", { __PG_RUNTIME_CONFIG__: { sandboxEnabled: true } });
        expect(isSandboxEnabled()).toBe(true);
    });
});
