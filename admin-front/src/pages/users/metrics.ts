import type { MetricItem } from "@pg/ui";

export type UserSummary = {
    total: number;
    active: number;
    invited: number;
    activationPending: number;
    suspended: number;
    disabled: number;
    makers: number;
    checkers: number;
    fourEyes: number;
    byRole: Record<string, number>;
    byStatus: Record<string, number>;
};

type Translate = (key: string) => string;

/**
 * The summary cards mirror the table filters exactly. Suspended and disabled are distinct
 * statuses: a disabled system account must never appear as a suspended operator.
 */
export const userMetricItems = (data: UserSummary, t: Translate): MetricItem[] => [
    { key: "total", label: t("Admin users"), value: String(data.total) },
    { key: "active", label: t("Active"), value: String(data.active), badge: t("Active"), badgeTone: "success" },
    {
        key: "invited",
        label: t("Invited"),
        value: String(data.invited),
        badge: data.invited > 0 ? t("Watch") : t("Clear"),
        badgeTone: data.invited > 0 ? "warning" : "success",
    },
    {
        key: "activation",
        label: t("Activation pending"),
        value: String(data.activationPending),
        badge: data.activationPending > 0 ? t("Watch") : t("Clear"),
        badgeTone: data.activationPending > 0 ? "warning" : "success",
    },
    {
        key: "suspended",
        label: t("Suspended"),
        value: String(data.suspended),
        badge: data.suspended > 0 ? t("Critical") : t("Clear"),
        badgeTone: data.suspended > 0 ? "danger" : "success",
    },
    {
        key: "disabled",
        label: t("Disabled"),
        value: String(data.disabled),
        badge: data.disabled > 0 ? t("Watch") : t("Clear"),
        badgeTone: data.disabled > 0 ? "warning" : "success",
    },
    { key: "makers", label: t("Makers"), value: String(data.makers) },
    { key: "checkers", label: t("Checkers"), value: String(data.checkers) },
];
