import { describe, expect, it } from "vitest";
import { userMetricItems, type UserSummary } from "@/pages/users/metrics";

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

describe("admin user summary cards", () => {
    it("shows suspended and disabled as separate, filter-matching counts", () => {
        const items = userMetricItems(summary, t);
        expect(items.find((item) => item.key === "suspended")).toMatchObject({
            label: "Suspended",
            value: "0",
            badgeTone: "success",
        });
        expect(items.find((item) => item.key === "disabled")).toMatchObject({
            label: "Disabled",
            value: "1",
            badgeTone: "warning",
        });
    });

    it("keeps the total and maker/checker coverage", () => {
        const items = userMetricItems(summary, t);
        expect(items.map((item) => item.key)).toEqual([
            "total",
            "active",
            "invited",
            "activation",
            "suspended",
            "disabled",
            "makers",
            "checkers",
        ]);
        expect(items.find((item) => item.key === "activation")).toMatchObject({
            label: "Activation pending",
            value: "2",
            badgeTone: "warning",
        });
        expect(items.find((item) => item.key === "total")?.value).toBe("29");
        expect(items.find((item) => item.key === "makers")?.value).toBe("17");
    });
});
