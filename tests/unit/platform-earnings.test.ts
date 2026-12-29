import { expect, test } from "vitest";
import { platformEarnings } from "../../admin-front/src/pages/transactions/earnings";

const posted = {
  confirmationIncome: "0.7500",
  confirmationCost: "0.3000",
  currentNetRevenue: "0.4500",
  totalChargedAmount: "25.0000",
};

test("earnings distinguish the share of payment from the commission margin", () => {
  expect(platformEarnings(posted, false)).toEqual({
    income: "0.7500", cost: "0.3000", net: "0.4500", adjustment: "0.0000", current: "0.4500",
    commissionRate: "3.00%", costRate: "1.20%", effectiveRate: "1.80%", margin: "60.00%",
  });
});

test("posted reversals retain four decimals and leave original rates unchanged", () => {
  expect(platformEarnings({ ...posted, currentNetRevenue: "-0.3001" }, false))
    .toMatchObject({ adjustment: "-0.7501", current: "-0.3001", margin: "60.00%" });
});

test("zero commission and zero volume have no defined margin or rates", () => {
  expect(platformEarnings({ ...posted, confirmationIncome: "0", totalChargedAmount: "0", currentNetRevenue: "-0.3" }, false))
    .toMatchObject({ margin: "—", effectiveRate: "—", net: "-0.3000" });
});

test("restricted, malformed and unposted amounts cannot turn into revenue", () => {
  expect(platformEarnings(posted, true)).toBeNull();
  for (const confirmationCost of [null, "", "NaN", "0.12345"]) {
    expect(platformEarnings({ ...posted, confirmationCost }, false)).toBeNull();
  }
});
