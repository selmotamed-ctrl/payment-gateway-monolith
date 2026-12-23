import { describe, expect, test } from "vitest";
import { isAppScopeRestrictedError } from "../../merchant-front/src/utils/errors/extractor";

describe("merchant dashboard app-scope restriction detection", () => {
    test("recognises APP_SCOPE_RESTRICTED", () => {
        expect(isAppScopeRestrictedError({ code: "APP_SCOPE_RESTRICTED", error: "scoped", errors: [], status: 403 })).toBe(true);
        expect(isAppScopeRestrictedError({ code: "app_scope_restricted", error: "scoped", errors: [], status: 403 })).toBe(true);
    });

    test("does not treat other errors as the scoped-account notice", () => {
        expect(isAppScopeRestrictedError({ code: "AUTH_INVALID", error: "invalid", errors: [], status: 401 })).toBe(false);
        expect(isAppScopeRestrictedError(null)).toBe(false);
    });
});
