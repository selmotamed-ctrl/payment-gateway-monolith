import { describe, expect, test } from "bun:test";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { parseInline, parseMarkdown, splitTableCells } from "../src/utils/markdown";
import {
  isSafeInternalRedirect,
  isSafeRedirectUrl,
  resolveCheckoutOrigin,
} from "../src/utils/security";
import {
  endOfDayIso,
  formatDate,
  isCapturedStatus,
  isOpenStatus,
  parseAnomalyAmount,
  parseAnomalyAmountDecimal,
  parseAnomalyPercent,
  prettyJson,
  safeJsonParse,
  startOfDayIso,
} from "../src/utils/format";
import { describeError } from "../src/utils/errors";
import { ApiRequestError, buildPortalHeaders, newIdempotencyKey, probeReadiness } from "../src/utils/api";
import { readinessDetail, readinessLoopRows, readinessQueueRows } from "../src/utils/readiness";
import { describeDeliveryState } from "../src/utils/deliveries";
import { CREDENTIAL_SCHEMES } from "../src/utils/labels";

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
    expect(blocks[3]).toMatchObject({ kind: "list", items: ["First point", "Second point"], ordered: false });
    expect(blocks[4]).toMatchObject({ kind: "code", text: '{"status":"ok"}' });
    expect(blocks[5]).toMatchObject({ kind: "quote", text: "Quoted note" });
  });

  test("empty or malformed input yields an array", () => {
    expect(parseMarkdown("")).toEqual([]);
    expect(parseMarkdown(null as any)).toEqual([]);
  });

  test("preserves heading levels and ordered lists", () => {
    const blocks = parseMarkdown("## Section\n\n1. First\n2. Second\n\n### Detail");
    expect(blocks[0]).toMatchObject({ kind: "heading", level: 2 });
    expect(blocks[1]).toMatchObject({ kind: "list", ordered: true, items: ["First", "Second"] });
    expect(blocks[2]).toMatchObject({ kind: "heading", level: 3 });
  });

  test("links are safe inline tokens and unsafe schemes stay plain text", () => {
    const safe = parseInline("See [manual](https://example.com/docs) and **bold** and `code`.");
    expect(safe.find((node) => node.kind === "link")).toMatchObject({
      kind: "link",
      text: "manual",
      href: "https://example.com/docs",
    });
    const unsafe = parseInline("[click](javascript:alert(1))");
    expect(unsafe.every((node) => node.kind !== "link")).toBe(true);
    expect(unsafe.map((node) => (node.kind === "text" ? node.text : "")).join("")).toContain("click");
    expect(parseInline("[x](//evil.example)").every((node) => node.kind !== "link")).toBe(true);
    expect(parseInline("![alt](https://example.com/a.png)")).toEqual([{ kind: "text", text: "alt" }]);
  });

  test("table cells split on unescaped pipes outside inline code", () => {
    expect(splitTableCells("| Mode | `a | b` |")).toEqual(["Mode", "`a | b`"]);
    expect(splitTableCells("| A | B \\| C |")).toEqual(["A", "B | C"]);
    const blocks = parseMarkdown("| A | B |\n| --- | --- |\n| 1 | `x | y` |");
    expect(blocks[0]!.tableHeader?.[1]).toEqual([{ kind: "text", text: "B" }]);
    expect(blocks[0]!.tableBody?.[0]?.[1]).toEqual([{ kind: "code", text: "x | y" }]);
  });
});

describe("security helpers", () => {
  test("checkout origin prefers embedding parent, then explicit allowlisted runtime config, then referrer", () => {
    const runtimeConfig = {
      checkoutOrigin: "https://checkout.example",
      checkoutOriginAllowlist: ["https://checkout.example"],
    };
    expect(
      resolveCheckoutOrigin({
        ancestorOrigin: "https://parent.example",
        runtimeConfig,
        referrer: "https://ref.example/page",
      }),
    ).toBe("https://parent.example");
    expect(
      resolveCheckoutOrigin({
        ancestorOrigin: "javascript:alert(1)",
        runtimeConfig,
        referrer: "https://ref.example/page",
      }),
    ).toBe("https://checkout.example");
    // A configured origin that is not explicitly allowlisted is ignored.
    expect(
      resolveCheckoutOrigin({
        runtimeConfig: { checkoutOrigin: "https://checkout.example", checkoutOriginAllowlist: ["https://other.example"] },
        referrer: "https://ref.example/page",
      }),
    ).toBe("https://ref.example");
    expect(
      resolveCheckoutOrigin({
        runtimeConfig: { checkoutOrigin: "https://checkout.example", checkoutOriginAllowlist: [] },
      }),
    ).toBeNull();
    expect(
      resolveCheckoutOrigin({
        runtimeConfig: { checkoutOrigin: "*", checkoutOriginAllowlist: ["*"] },
      }),
    ).toBeNull();
    expect(resolveCheckoutOrigin({ referrer: "https://ref.example/page?x=1" })).toBe("https://ref.example");
    expect(resolveCheckoutOrigin({ referrer: "javascript:x" })).toBeNull();
    expect(resolveCheckoutOrigin({})).toBeNull();
    // Legacy positional form remains compatible; widget-frame never uses it.
    expect(resolveCheckoutOrigin("https://checkout.example" as any)).toBe("https://checkout.example");
  });

  test("redirect URL validation accepts only absolute http(s) without credentials", () => {
    expect(isSafeRedirectUrl("https://shop.example/return?x=1")).toBe(true);
    expect(isSafeRedirectUrl("http://localhost:3000/return")).toBe(true);
    for (const bad of ["javascript:alert(1)", "data:text/html,x", "//evil.com", "/relative", "https://u:p@x.example", "", null]) {
      expect(isSafeRedirectUrl(bad), String(bad)).toBe(false);
    }
  });

  test("internal post-login redirects reject protocol-relative and backslash targets", () => {
    expect(isSafeInternalRedirect("/dashboard?tab=2")).toBe("/dashboard?tab=2");
    expect(isSafeInternalRedirect("/hosted/redirect/abc?plane=LIVE")).toBe("/hosted/redirect/abc?plane=LIVE");
    for (const bad of ["//evil.example/x", "/\\evil.example", "https://evil.example", "javascript:alert(1)", "/a\\b", "/a\nb", "", null]) {
      expect(isSafeInternalRedirect(bad), String(bad)).toBeNull();
    }
  });

  test("widget source and env examples never bake the local checkout origin", () => {
    const root = resolve(import.meta.dir, "..");
    const envExample = readFileSync(join(root, ".env.example"), "utf8");
    expect(envExample).not.toContain("localhost:4103");
    expect(envExample).not.toContain("VITE_CHECKOUT_ORIGIN=");
    if (existsSync(join(root, ".env"))) {
      const envLocal = readFileSync(join(root, ".env"), "utf8");
      expect(envLocal).not.toContain("localhost:4103");
      expect(envLocal).not.toContain("VITE_CHECKOUT_ORIGIN=");
    }
    const widgetSource = readFileSync(join(root, "src/pages/hosted/widget-frame.tsx"), "utf8");
    expect(widgetSource).not.toContain("VITE_CHECKOUT_ORIGIN");
    expect(widgetSource).not.toContain("localhost:4103");
    expect(widgetSource).not.toContain("import.meta.env");
    const securitySource = readFileSync(join(root, "src/utils/security.ts"), "utf8");
    expect(securitySource).not.toContain("localhost:4103");
    const distAssets = join(root, "dist");
    if (existsSync(distAssets)) {
      const walk = (dir: string): string[] =>
        readdirSync(dir).flatMap((entry) => {
          const full = join(dir, entry);
          return statSync(full).isDirectory() ? walk(full) : /\.(js|css|html)$/.test(entry) ? [full] : [];
        });
      for (const file of walk(distAssets)) {
        expect(readFileSync(file, "utf8"), file).not.toContain("localhost:4103");
      }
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

  test("anomaly amount preserves an explicit zero and percent clamps", () => {
    expect(parseAnomalyAmount("0")).toBe(0);
    expect(parseAnomalyAmount(0)).toBe(0);
    expect(parseAnomalyAmount("0.15")).toBe(0.15);
    expect(parseAnomalyAmount("")).toBe(0.15);
    expect(parseAnomalyAmount("nonsense")).toBe(0.15);
    expect(parseAnomalyAmount("-4")).toBe(0);
    expect(parseAnomalyAmountDecimal("0")).toBe("0");
    expect(parseAnomalyAmountDecimal("123456789012345678.1234")).toBe("123456789012345678.1234");
    expect(parseAnomalyAmountDecimal("")).toBe("0.15");
    expect(parseAnomalyAmountDecimal("nonsense")).toBe("0.15");
    expect(parseAnomalyAmountDecimal("Infinity")).toBe("0.15");
    expect(parseAnomalyAmountDecimal("-4")).toBe("0");
    expect(parseAnomalyPercent(150)).toBe(100);
    expect(parseAnomalyPercent(-5)).toBe(0);
    expect(parseAnomalyPercent(undefined)).toBe(0);
  });

  test("credential schemes include HMAC", () => {
    expect([...CREDENTIAL_SCHEMES]).toEqual(["API_KEY", "BEARER", "HMAC"]);
  });
});

describe("localized API error descriptions", () => {
  const t = (key: string) => `AR:${key}`;

  test("maps known backend codes through the catalogue", () => {
    expect(describeError(new ApiRequestError(401, "INVALID_CREDENTIALS", "bad"), t)).toBe("AR:Invalid username or password");
    expect(describeError(new ApiRequestError(409, "TRANSACTION_STATE_INVALID", "bad"), t)).toBe(
      "AR:This action is not allowed in the transaction's current state.",
    );
    expect(describeError(new ApiRequestError(409, "COLLECTION_MODE_NOT_SIMULATABLE", "bad"), t)).toBe(
      "AR:QR and push simulation is only available for open async attempts.",
    );
    expect(describeError(new ApiRequestError(409, "REFUND_EXCEEDS_CAPTURED_AMOUNT", "bad"), t)).toBe(
      "AR:Refund would exceed the captured amount.",
    );
    expect(describeError(new ApiRequestError(404, "STATEMENT_NOT_FOUND", "bad"), t)).toBe("AR:Statement not found.");
  });

  test("falls back to the backend message for unknown codes", () => {
    expect(describeError(new ApiRequestError(400, "SOMETHING_NEW", "Custom backend message"), t)).toBe("Custom backend message");
    expect(describeError(new Error("network down"), t)).toBe("network down");
    expect(describeError(null, t)).toBe("AR:Something went wrong");
  });
});

describe("readiness, deliveries and portal request headers", () => {
  test("readiness helpers summarise 503 not-ready bodies with schema, loops and queues", async () => {
    const originalFetch = globalThis.fetch;
    const notReady = {
      status: "not_ready",
      ready: false,
      service: "fake-rails-back",
      storeMode: "sqlite",
      store: { mode: "sqlite", engine: "sqlite", schemaVersion: 5, latestSchemaVersion: 6, supported: true },
      schemaVersion: 5,
      latestSchemaVersion: 6,
      catalog: { engine: "sqlite", migrationModel: "versioned-forward-only" },
      loops: {
        autoApproval: { enabled: true, ticks: 12, lastRunAtMs: 1000 },
        holdSweep: { enabled: true, ticks: 3, lastRunAtMs: 2000 },
      },
      queues: {
        webhooksQueued: 4,
        webhooksFailed: 1,
        idempotencyInProgress: 2,
        idempotencyCompleted: 9,
        pendingTransactions: 5,
      },
      metrics: { railRequests: 7, socketResets: 0, sseClients: 1 },
    };
    globalThis.fetch = (async () =>
      new Response(JSON.stringify(notReady), {
        status: 503,
        headers: { "content-type": "application/json" },
      })) as typeof fetch;
    try {
      const probe = await probeReadiness();
      expect(probe.ok).toBe(false);
      expect(probe.status).toBe(503);
      expect(probe.data?.ready).toBe(false);
      expect(probe.error?.code).toBe("NOT_READY");
      expect(readinessDetail(probe)).toBe("fake-rails-back · not_ready · sqlite · schema 5/6");
      expect(readinessQueueRows(probe.data).find((row) => row.key === "Queued webhooks")?.value).toBe(4);
      expect(readinessQueueRows(probe.data).find((row) => row.key === "Pending transactions")?.value).toBe(5);
      expect(readinessLoopRows(probe.data).find((row) => row.key === "Auto-approval loop")).toMatchObject({
        enabled: true,
        ticks: 12,
      });
    } finally {
      globalThis.fetch = originalFetch;
    }
  });

  test("probeReadiness reports network errors cleanly", async () => {
    const originalFetch = globalThis.fetch;
    globalThis.fetch = (async () => {
      throw new Error("offline");
    }) as typeof fetch;
    try {
      const probe = await probeReadiness();
      expect(probe.ok).toBe(false);
      expect(probe.status).toBe(0);
      expect(probe.error?.code).toBe("NETWORK_ERROR");
      expect(readinessDetail(probe)).toBe("offline");
    } finally {
      globalThis.fetch = originalFetch;
    }
  });

  test("delivery outcome uses the returned delivery state, not optimistic success", () => {
    expect(describeDeliveryState({ state: "SENT" })).toEqual({ tone: "success", key: "Delivery sent" });
    expect(describeDeliveryState({ state: "FAILED", error: "connection refused" })).toEqual({
      tone: "danger",
      key: "Delivery failed",
      detail: "connection refused",
    });
    expect(describeDeliveryState({ state: "FAILED", response_status: 502 })).toEqual({
      tone: "danger",
      key: "Delivery failed",
      detail: "HTTP 502",
    });
    expect(describeDeliveryState({ state: "QUEUED" })).toEqual({ tone: "warning", key: "Delivery still queued" });
    expect(describeDeliveryState(null)).toEqual({ tone: "warning", key: "Delivery state unknown" });
  });

  test("mutation requests carry an Idempotency-Key while reads do not", () => {
    const postHeaders = buildPortalHeaders("POST", { "x-custom": "1" });
    expect(postHeaders["Idempotency-Key"]).toBeTruthy();
    expect(postHeaders["Idempotency-Key"]!.length).toBeGreaterThan(8);
    expect(postHeaders["Idempotency-Key"]).not.toBe(buildPortalHeaders("POST")["Idempotency-Key"]);
    expect(postHeaders["x-custom"]).toBe("1");
    expect(postHeaders.authorization).toBeUndefined();
    const explicit = buildPortalHeaders("PATCH", { "idempotency-key": "business-key" });
    expect(explicit["idempotency-key"]).toBe("business-key");
    expect(Object.keys(explicit).filter((name) => name.toLowerCase() === "idempotency-key")).toHaveLength(1);
    expect(buildPortalHeaders("GET")["Idempotency-Key"]).toBeUndefined();
    expect(buildPortalHeaders("PUT")["Idempotency-Key"]).toBeTruthy();
    expect(newIdempotencyKey()).not.toBe(newIdempotencyKey());
  });
});
