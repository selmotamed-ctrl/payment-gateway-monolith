// The checkout rail-field schema is pure (no Vue), so the root Vitest project can
// exercise the real module. `t()` is mocked so the exact catalogue keys are asserted.
import { describe, expect, test, vi } from "vitest";

vi.mock("@/plugins/i18n", () => ({
  i18n: { global: { t: (key: string) => `T:${key}` } },
}));

import { buildRailFieldSchema } from "../../checkout-front/src/utils/zReady";
import { normalizePhone as adminPhone } from "../../admin-front/src/utils/arabic";
import { normalizePhone as checkoutPhone } from "../../checkout-front/src/utils/arabic";
import { normalizePhone as merchantPhone } from "../../merchant-front/src/utils/arabic";
import type { RailFieldDescriptor } from "../../checkout-front/src/components/renderers/types";

const walletField = (overrides: Partial<RailFieldDescriptor> = {}): RailFieldDescriptor => ({
  key: "wallet_id",
  labelAr: "رقم المحفظة",
  labelEn: "Wallet id",
  inputType: "wallet_id",
  required: false,
  regex: null,
  ...overrides,
});

describe("checkout rail field schema: wallet id", () => {
  test("the rail's own regex is the only format rule", () => {
    const schema = buildRailFieldSchema(
      walletField({ key: "wallet", regex: "^W-[0-9]{6}$", required: true }),
      { railCode: "custom_wallet" },
    );
    expect(schema.safeParse("W-123456").success).toBe(true);
    // The old hard-coded NeomPay pattern must not shadow another rail's format.
    expect(schema.safeParse("NP-000000000000").success).toBe(false);
    expect(schema.safeParse("nope").success).toBe(false);
  });

  test("the NeomPay fallback only applies to the seeded rail when no regex is supplied", () => {
    const seeded = buildRailFieldSchema(walletField(), { railCode: "neompay_wallet" });
    expect(seeded.safeParse("NP-123456789012").success).toBe(true);
    expect(seeded.safeParse("W-123456").success).toBe(false);

    const other = buildRailFieldSchema(walletField(), { railCode: "other_wallet" });
    expect(other.safeParse("W-123456").success).toBe(true);
    expect(other.safeParse("NP-123456789012").success).toBe(true);
  });

  test("an optional empty value is valid and a required empty value is translated", () => {
    const optional = buildRailFieldSchema(walletField({ regex: "^W-[0-9]{6}$", required: false }));
    expect(optional.safeParse("").success).toBe(true);

    const required = buildRailFieldSchema(walletField({ regex: "^W-[0-9]{6}$", required: true }));
    const result = required.safeParse("");
    expect(result.success).toBe(false);
    if (!result.success) {
      expect(result.error.issues[0]?.message).toBe("T:this field is required");
    }
  });

  test("an invalid server regex is ignored instead of blocking a valid value", () => {
    const schema = buildRailFieldSchema(walletField({ regex: "[unterminated" }));
    expect(schema.safeParse("W-123456").success).toBe(true);
  });
});

describe("Libyan phone normalization", () => {
  const portals = [adminPhone, merchantPhone, checkoutPhone];

  test("every portal treats 00218 as the Libyan country prefix", () => {
    for (const normalize of portals) {
      expect(normalize("00218912345678")).toBe("0912345678");
      expect(normalize("+218912345678")).toBe("0912345678");
      expect(normalize("218912345678")).toBe("0912345678");
      expect(normalize("0912345678")).toBe("0912345678");
      // Arabic-Indic digits are converted before the prefix handling.
      expect(normalize("٠٠٢١٨٩١٢٣٤٥٦٧٨")).toBe("0912345678");
      expect(normalize("00218912345678", "E164")).toBe("+218912345678");
    }
  });
});
