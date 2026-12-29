import Decimal from "decimal.js";
import type { AttemptDetail } from "./types";

type PostedAmounts = Pick<AttemptDetail["attempt"], "confirmationIncome" | "confirmationCost" | "currentNetRevenue" | "totalChargedAmount">;

function amount(value: string | null | undefined) {
    return value && /^-?\d+(?:\.\d{1,4})?$/.test(value) ? new Decimal(value) : null;
}

function rate(value: Decimal, base: Decimal | null) {
    return base?.gt(0) ? value.times(100).div(base).toFixed(2, Decimal.ROUND_HALF_UP) + "%" : "—";
}

export function platformEarnings(attempt: PostedAmounts, restricted: boolean) {
    if (restricted) return null;
    const income = amount(attempt.confirmationIncome);
    const cost = amount(attempt.confirmationCost);
    const current = amount(attempt.currentNetRevenue);
    if (!income || !cost || !current) return null;
    const charged = amount(attempt.totalChargedAmount);
    const net = income.minus(cost);
    return {
        income: income.toFixed(4),
        cost: cost.toFixed(4),
        net: net.toFixed(4),
        adjustment: current.minus(net).toFixed(4),
        current: current.toFixed(4),
        commissionRate: rate(income, charged),
        costRate: rate(cost, charged),
        effectiveRate: rate(net, charged),
        margin: rate(net, income),
    };
}
