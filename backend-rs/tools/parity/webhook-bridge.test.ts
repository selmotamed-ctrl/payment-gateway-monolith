import { describe, expect, test } from "bun:test";
import { coreInboundPath, forwardedHeaders } from "./webhook-bridge";

describe("webhook bridge path mapping", () => {
  test("maps the Fake Rails inbound URL onto the core checkout route", () => {
    expect(coreInboundPath("/api/v1/inbound/edfali/SANDBOX/edfali-webhook")).toBe(
      "/internal/checkout/inbound/edfali/SANDBOX/edfali-webhook",
    );
    expect(coreInboundPath("/api/v1/inbound/cbl_lypay/sandbox/ly_pay-webhook")).toBe(
      "/internal/checkout/inbound/cbl_lypay/sandbox/ly_pay-webhook",
    );
  });

  test("refuses paths outside the bridge contract", () => {
    expect(coreInboundPath("/health")).toBeNull();
    expect(coreInboundPath("/api/v1/inbound/")).toBeNull();
    expect(coreInboundPath("/api/v1/inbound/../admin/merchants")).toBeNull();
  });
});

describe("webhook bridge headers", () => {
  test("keeps the signature headers and drops hop-by-hop/length headers", () => {
    const headers = forwardedHeaders({
      host: "127.0.0.1:9999",
      "content-length": "123",
      connection: "keep-alive",
      "transfer-encoding": "chunked",
      "content-type": "application/json",
      "x-signature": "deadbeef",
      "x-timestamp": "1700000000",
      "user-agent": "fake-rails",
    });
    expect(headers).toEqual({
      "content-type": "application/json",
      "x-signature": "deadbeef",
      "x-timestamp": "1700000000",
      "user-agent": "fake-rails",
      "x-edge-service": "checkout-back",
    });
    expect(
      forwardedHeaders({ "content-type": "application/json" }, { clientIp: "192.0.2.10" })[
        "x-real-client-ip"
      ],
    ).toBe("192.0.2.10");
  });
});
