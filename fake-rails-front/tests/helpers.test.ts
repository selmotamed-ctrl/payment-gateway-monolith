import { describe, expect, test } from "bun:test";
import { parseMarkdown } from "../src/utils/markdown";
import { resolveCheckoutOrigin, isSafeRedirectUrl } from "../src/utils/security";
import {
  endOfDayIso,
  formatDate,
  isCapturedStatus,
  isOpenStatus,
  prettyJson,
  safeJsonParse,
  startOfDayIso,
} from "../src/utils/format";
import { describeError } from "../src/utils/errors";
import { ApiRequestError } from "../src/utils/api";

describe("markdown documentation renderer", () => {
  const source = [
    "# Provider manual",
    "",
    "Two-step **OTP** flow with `api_key` auth.",
    "",
    "| Mode | Meaning |",
    "| --- | --- |",
    "| OTP_PULL | Customer enters an OTP |",
    "| QR_DISPLAY | Scan the QR |",
    "",
    "- First point",
    "- Second point",
    "",
    "```json",
    '{"status":"ok"}',
    "```",
    "",
    "> Quoted note",
  ].join("\n");

  test("parses headings, paragraphs, tables, lists, code and quotes", () => {
    const blocks = parseMarkdown(source);
    expect(blocks[0]).toMatchObject({ kind: "heading", level: 1, text: "Provider manual" });
    expect(blocks[1]).toMatchObject({ kind: "paragraph", text: "Two-step OTP flow with api_key auth." });
    expect(blocks[2]).toMatchObject({ kind: "table", header: ["Mode", "Meaning"] });
    expect(blocks[2]!.rows).toEqual(["OTP_PULL | Customer enters an OTP", "QR_DISPLAY | Scan the QR"]);
    expect(blocks[3]).toMatchObject({ kind: "list", items: ["First point", "Second point"] });
    expect(blocks[4]).toMatchObject({ kind: "code", text: '{"status":"ok"}' });
    expect(blocks[5]).toMatchObject({ kind: "quote", text: "Quoted note" });
  });

  test("empty or malformed input yields an array", () => {
    expect(parseMarkdown("")).toEqual([]);
    expect(parseMarkdown(null as any)).toEqual([]);
  });
});

describe("security helpers", () => {
  test("checkout origin resolution never returns wildcard or javascript", () => {
    expect(resolveCheckoutOrigin("https://checkout.example/path")).toBe("https://checkout.example");
    expect(resolveCheckoutOrigin(undefined, "https://parent.example")).toBe("https://parent.example");
    expect(resolveCheckoutOrigin(undefined, undefined, "https://ref.example/page?x=1")).toBe("https://ref.example");
    expect(resolveCheckoutOrigin("*", "", "")).toBeNull();
    expect(resolveCheckoutOrigin("javascript:x")).toBeNull();
  });

  test("redirect URL validation accepts only absolute http(s) without credentials", () => {
    expect(isSafeRedirectUrl("https://shop.example/return?x=1")).toBe(true);
    expect(isSafeRedirectUrl("http://localhost:3000/return")).toBe(true);
    for (const bad of ["javascript:alert(1)", "data:text/html,x", "//evil.com", "/relative", "https://u:p@x.example", "", null]) {
      expect(isSafeRedirectUrl(bad), String(bad)).toBe(false);
    }
  });
});

describe("formatting and status helpers", () => {
  test("safe JSON parsing and pretty printing", () => {
    expect(safeJsonParse('{"a":1}', {})).toEqual({ a: 1 });
    expect(safeJsonParse("not json", { ok: false })).toEqual({ ok: false });
    expect(prettyJson('{"a":1}')).toBe('{\n  "a": 1\n}');
    expect(prettyJson("plain")).toBe("plain");
  });

  test("date window and status helpers match lifecycle rules", () => {
    expect(startOfDayIso("2026-12-17")).toBe("2026-12-17T00:00:00.000Z");
    expect(endOfDayIso("2026-12-17")).toBe("2026-12-17T23:59:59.999Z");
    expect(startOfDayIso("")).toBeUndefined();
    expect(formatDate("2026-12-17T10:20:30.000Z")).toBe("2026-12-17");
    for (const status of ["INITIATED", "AWAITING_ACTION", "AUTHORIZED", "authorized"]) {
      expect(isOpenStatus(status)).toBe(true);
    }
    for (const status of ["PAID", "FAILED", "CANCELLED", "refunded"]) {
      expect(isOpenStatus(status)).toBe(false);
      expect(isCapturedStatus(status)).toBe(status !== "FAILED" && status !== "CANCELLED");
    }
  });
});

describe("localized API error descriptions", () => {
  const t = (key: string) => `AR:${key}`;

  test("maps known backend codes through the catalogue", () => {
    expect(describeError(new ApiRequestError(401, "INVALID_CREDENTIALS", "bad"), t)).toBe("AR:Invalid username or password");
    expect(describeError(new ApiRequestError(409, "TRANSACTION_STATE_INVALID", "bad"), t)).toBe(
      "AR:This action is not allowed in the transaction's current state.",
    );
  });

  test("falls back to the backend message for unknown codes", () => {
    expect(describeError(new ApiRequestError(400, "SOMETHING_NEW", "Custom backend message"), t)).toBe("Custom backend message");
    expect(describeError(new Error("network down"), t)).toBe("network down");
    expect(describeError(null, t)).toBe("AR:Something went wrong");
  });
});
