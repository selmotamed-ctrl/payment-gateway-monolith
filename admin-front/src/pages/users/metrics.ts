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
 * Headline counts for the directory: who can sign in and what is waiting on a person.
 * `invited` and `activationPending` deliberately overlap (an accepted invitation is still an
 * invited account until a second checker activates it), so they are never summed as states.
 */
export const userPrimaryMetricItems = (data: UserSummary, t: Translate): MetricItem[] => [
    { key: "total", label: t("Total"), value: String(data.total) },
    { key: "active", label: t("Active"), value: String(data.active) },
    { key: "invited", label: t("Invited"), value: String(data.invited) },
    {
        key: "activation",
        label: t("Activation pending"),
        value: String(data.activationPending),
    },
];

/**
 * Supporting totals. Suspended/disabled are separate statuses; a disabled system account must
 * never be presented as a suspended operator. Tone is text/dot emphasis, not a tinted row.
 */
export const userSecondaryMetricItems = (data: UserSummary, t: Translate): MetricItem[] => [
    {
        key: "suspended",
        label: t("Suspended"),
        value: String(data.suspended),
        tone: data.suspended > 0 ? "danger" : "neutral",
    },
    {
        key: "disabled",
        label: t("Disabled"),
        value: String(data.disabled),
        tone: data.disabled > 0 ? "warning" : "neutral",
    },
    { key: "makers", label: t("Makers"), value: String(data.makers) },
    { key: "checkers", label: t("Checkers"), value: String(data.checkers) },
];

/** Flat list kept for callers that still render one strip. */
export const userMetricItems = (data: UserSummary, t: Translate): MetricItem[] => [
    ...userPrimaryMetricItems(data, t),
    ...userSecondaryMetricItems(data, t),
];
