import { describe, expect, test } from "vitest";
import { transactionExecutionPlane } from "../executionPlane";

describe("transaction provider badge execution plane", () => {
    test("sandbox mirror routes render the Sandbox plane", () => {
        expect(transactionExecutionPlane(true)).toBe("SANDBOX");
    });

    test("live routes and absent meta render the Live plane", () => {
        expect(transactionExecutionPlane(false)).toBe("LIVE");
        expect(transactionExecutionPlane(undefined)).toBe("LIVE");
    });
});
