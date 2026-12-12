import { describe, expect, it } from "vitest";
import {
    userMetricItems,
    userPrimaryMetricItems,
    userSecondaryMetricItems,
    type UserSummary,
} from "@/pages/users/metrics";

const summary: UserSummary = {
    total: 29,
    active: 19,
    invited: 9,
    activationPending: 2,
    suspended: 0,
    disabled: 1,
    makers: 17,
    checkers: 17,
    fourEyes: 9,
    byRole: {},
    byStatus: {},
};

const t = (key: string) => key;

describe("admin user summary groups", () => {
    it("puts the four headline counts first and keeps invited/activation distinct", () => {
        const items = userPrimaryMetricItems(summary, t);
        expect(items.map((item) => item.key)).toEqual(["total", "active", "invited", "activation"]);
        expect(items.find((item) => item.key === "total")?.value).toBe("29");
        expect(items.find((item) => item.key === "activation")).toMatchObject({
            label: "Activation pending",
            value: "2",
        });
        // No repeated Watch/Clear chips on the headline plane.
        expect(items.every((item) => !item.badge)).toBe(true);
    });

    it("keeps suspended and disabled as separate, filter-matching supporting totals", () => {
        const items = userSecondaryMetricItems(summary, t);
        expect(items.map((item) => item.key)).toEqual(["suspended", "disabled", "makers", "checkers"]);
        expect(items.find((item) => item.key === "suspended")).toMatchObject({
            label: "Suspended",
            value: "0",
            tone: "neutral",
        });
        expect(items.find((item) => item.key === "disabled")).toMatchObject({
            label: "Disabled",
            value: "1",
            tone: "warning",
        });
        expect(items.find((item) => item.key === "makers")?.value).toBe("17");
    });

    it("keeps the flat compatibility list in primary-then-supporting order", () => {
        expect(userMetricItems(summary, t).map((item) => item.key)).toEqual([
            "total",
            "active",
            "invited",
            "activation",
            "suspended",
            "disabled",
            "makers",
            "checkers",
        ]);
    });
});
