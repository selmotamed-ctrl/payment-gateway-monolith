import { describe, expect, test } from "vitest";
import { isAppScopeRestrictedError } from "../../merchant-front/src/utils/errors/extractor";

describe("merchant dashboard app-scope restriction detection", () => {
    test("recognises APP_SCOPE_RESTRICTED from extracted and raw core error shapes", () => {
        expect(isAppScopeRestrictedError({ code: "APP_SCOPE_RESTRICTED", error: "scoped", errors: [], status: 403 })).toBe(true);
        expect(isAppScopeRestrictedError({ code: "app_scope_restricted", error: "scoped", errors: [], status: 403 })).toBe(true);
        // Core errors carry { code, message, reference } without status; extractApiError returns null.
        expect(isAppScopeRestrictedError({ response: { status: 403, data: { code: "APP_SCOPE_RESTRICTED", message: "restricted" } } })).toBe(true);
    });

    test("does not treat other errors as the scoped-account notice", () => {
        expect(isAppScopeRestrictedError({ code: "AUTH_INVALID", error: "invalid", errors: [], status: 401 })).toBe(false);
        expect(isAppScopeRestrictedError({ response: { data: { code: "AUTH_INVALID" } } })).toBe(false);
        expect(isAppScopeRestrictedError(null)).toBe(false);
    });
});
