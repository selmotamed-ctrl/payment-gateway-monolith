export type LinkEntityStatus = {
    id: string;
    name: string | null;
    status: string;
    currency?: string;
};

export type LinkAttemptsSummary = {
    total: number;
    succeeded: number;
    inProgress: number;
    unknown: number;
    failed: number;
    cancelled: number;
    expired: number;
    blocked: number;
    refunded: number;
    disputed: number;
};

export type LinkDetailRecord = {
    id: string;
    key: string;
    title: string | null;
    description: string | null;
    amount: string;
    currency: string;
    state: string;
    feeBearer: string;
    splitRatioJson?: Record<string, unknown> | null;
    infiniteUse: boolean;
    useCount: number;
    confirmedCount: number;
    activeLockedCount: number;
    expiresAt: string | null;
    redirectUrl: string | null;
    railWhitelist: string[] | null;
    env?: string;
    createdAt: string;
    updatedAt?: string | null;
    applicationId?: string;
    walletId?: string;
};

export type LinkAttemptRecord = {
    id: string;
    reference: string;
    status: string;
    substatus?: string | null;
    canonicalError?: string | null;
    mode?: string | null;
    subMode?: string | null;
    railCode?: string | null;
    railNameEn?: string | null;
    railNameAr?: string | null;
    providerReference?: string | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    requestedAmount?: string | null;
    surchargeAmount?: string | null;
    totalChargedAmount?: string | null;
    amount?: string | null;
    platformCommissionAmount?: string | null;
    netMerchantAmount?: string | null;
    currency: string;
    feeBearer?: string | null;
    settlementTarget?: string | null;
    createdAt: string;
    updatedAt?: string | null;
    terminalAt?: string | null;
    expiresAt?: string | null;
};

export type LinkDetailPayload = {
    link: LinkDetailRecord;
    application: LinkEntityStatus | null;
    wallet: LinkEntityStatus | null;
    merchantStatus: string | null;
    availableSlots: number | null;
    attemptsSummary: LinkAttemptsSummary;
    attempts: LinkAttemptRecord[];
};

export function summarizeAttempts(attempts: LinkAttemptRecord[]): LinkAttemptsSummary {
    const summary: LinkAttemptsSummary = {
        total: 0,
        succeeded: 0,
        inProgress: 0,
        unknown: 0,
        failed: 0,
        cancelled: 0,
        expired: 0,
        blocked: 0,
        refunded: 0,
        disputed: 0,
    };
    for (const attempt of attempts) {
        summary.total += 1;
        switch (attempt.status) {
            case "SUCCEEDED":
                summary.succeeded += 1;
                break;
            case "UNKNOWN":
                summary.unknown += 1;
                summary.inProgress += 1;
                break;
            case "CREATED":
            case "INITIATING":
            case "AWAITING_CUSTOMER":
            case "AUTHORIZING":
            case "VERIFYING":
                summary.inProgress += 1;
                break;
            case "FAILED":
                summary.failed += 1;
                break;
            case "CANCELLED":
                summary.cancelled += 1;
                break;
            case "EXPIRED":
                summary.expired += 1;
                break;
            case "BLOCKED":
                summary.blocked += 1;
                break;
            case "REFUNDED":
            case "PARTIALLY_REFUNDED":
                summary.refunded += 1;
                break;
            case "DISPUTED":
                summary.disputed += 1;
                break;
        }
    }
    return summary;
}

export function attemptAmountOf(attempt: LinkAttemptRecord): string {
    return String(attempt.totalChargedAmount ?? attempt.amount ?? attempt.requestedAmount ?? "0.0000");
}

export function formatUses(link: Pick<LinkDetailRecord, "confirmedCount" | "useCount" | "infiniteUse">): string {
    const limit = link.infiniteUse ? "∞" : String(link.useCount ?? 1);
    return `${link.confirmedCount ?? 0}/${limit}`;
}

export function computeAvailableSlots(link: Pick<LinkDetailRecord, "confirmedCount" | "activeLockedCount" | "useCount" | "infiniteUse">): number | null {
    if (link.infiniteUse) return null;
    return Math.max(0, (link.useCount ?? 1) - (link.confirmedCount ?? 0) - (link.activeLockedCount ?? 0));
}

export function railDisplayName(attempt: LinkAttemptRecord, ar: boolean): string {
    const localized = ar ? attempt.railNameAr || attempt.railNameEn : attempt.railNameEn || attempt.railNameAr;
    if (localized && attempt.railCode) return `${localized} (${attempt.railCode})`;
    return localized || attempt.railCode || "—";
}

export function formatTimestamp(value: string | null | undefined, locale: "ar" | "en"): string {
    if (!value) return "—";
    const parsed = new Date(value);
    if (Number.isNaN(parsed.getTime())) return String(value);
    return parsed.toLocaleString(locale === "ar" ? "ar" : "en", {
        dateStyle: "medium",
        timeStyle: "short",
    });
}

export function normalizeLinkDetailPayload(
    linkEnvelope: Record<string, any>,
    attemptsList?: LinkAttemptRecord[],
): LinkDetailPayload {
    const link = (linkEnvelope.link ?? linkEnvelope) as LinkDetailRecord;
    const attempts = Array.isArray(attemptsList)
        ? attemptsList
        : Array.isArray(linkEnvelope.attempts)
          ? (linkEnvelope.attempts as LinkAttemptRecord[])
          : [];
    const attemptsSummary = (linkEnvelope.attemptsSummary ?? summarizeAttempts(attempts)) as LinkAttemptsSummary;
    const availableSlots =
        typeof linkEnvelope.availableSlots === "number" || linkEnvelope.availableSlots === null
            ? linkEnvelope.availableSlots
            : computeAvailableSlots(link);
    return {
        link,
        application: (linkEnvelope.application ?? null) as LinkEntityStatus | null,
        wallet: (linkEnvelope.wallet ?? null) as LinkEntityStatus | null,
        merchantStatus: typeof linkEnvelope.merchantStatus === "string" ? linkEnvelope.merchantStatus : null,
        availableSlots,
        attemptsSummary,
        attempts,
    };
}
