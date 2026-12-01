/**
 * Loopback webhook bridge for the Fake Rails journey matrix.
 *
 * Fake Rails dispatches webhooks to `${CORE_INBOUND_BASE_URL}/{gateway}/{env}/{pathToken}`. In the
 * dual-core replay there is no checkout edge on that URL, and the core's inbound route is
 * mTLS-only. This bridge receives the emulator's plain HTTP webhook and forwards it verbatim to
 * the core under test over the checkout client certificate, preserving the raw body (the
 * signature is over those bytes) and the signature/timestamp headers.
 *
 * The target is mutable so the caller can point one emulator at the TypeScript core and another
 * at the Rust core. A bridge with no target answers 503 instead of silently accepting a webhook.
 */

import { httpRequest } from "./http-client";
import type { CorePki } from "./core-pki";

export interface WebhookBridgeTarget {
  coreBaseUrl: string;
  pki: CorePki;
}

export interface WebhookBridge {
  /** Plain HTTP origin the Fake Rails emulator posts to. */
  baseUrl: string;
  /** Value for `CORE_INBOUND_BASE_URL` (append `/{gateway}/{env}/{token}`). */
  inboundBaseUrl: string;
  setTarget: (target: WebhookBridgeTarget | null) => void;
  /** Paths received, for diagnostics. Bodies and headers are never retained. */
  received: () => string[];
  stop: () => Promise<void>;
}

/** `/api/v1/inbound/{gateway}/{env}/{token}` -> `/internal/checkout/inbound/{gateway}/{env}/{token}`. */
export const coreInboundPath = (incomingPath: string): string | null => {
  const prefix = "/api/v1/inbound/";
  if (!incomingPath.startsWith(prefix)) return null;
  const rest = incomingPath.slice(prefix.length);
  if (rest.length === 0 || rest.includes("..")) return null;
  return `/internal/checkout/inbound/${rest}`;
};

/** Headers kept when forwarding; hop-by-hop and length headers are recomputed by the client. */
export const forwardedHeaders = (
  incoming: Record<string, string | undefined>,
  options: { clientIp?: string } = {},
): Record<string, string> => {
  const dropped = new Set([
    "host",
    "content-length",
    "connection",
    "keep-alive",
    "transfer-encoding",
    "upgrade",
    "proxy-connection",
  ]);
  const headers: Record<string, string> = {};
  for (const [name, value] of Object.entries(incoming)) {
    const key = name.toLowerCase();
    if (dropped.has(key) || value === undefined) continue;
    headers[key] = value;
  }
  headers["x-edge-service"] = "checkout-back";
  if (options.clientIp) headers["x-real-client-ip"] = options.clientIp;
  return headers;
};

export interface StartWebhookBridgeOptions {
  port?: number;
  hostname?: string;
  /** Forward timeout (default 15 s). */
  timeoutMs?: number;
  /**
   * Client address the trusted checkout edge reports. The seeded channels allow the
   * documentation range 192.0.2.0/24; the bridge is mTLS-authenticated exactly like checkout-back,
   * so it may assert that address for the local emulator.
   */
  clientIp?: string;
}

export const startWebhookBridge = (
  options: StartWebhookBridgeOptions = {},
): WebhookBridge => {
  let target: WebhookBridgeTarget | null = null;
  const received: string[] = [];
  const timeoutMs = options.timeoutMs ?? 15_000;
  const clientIp =
    options.clientIp ?? process.env.PARITY_WEBHOOK_CLIENT_IP ?? "192.0.2.10";

  const server = Bun.serve({
    port: options.port ?? 0,
    hostname: options.hostname ?? "127.0.0.1",
    async fetch(request) {
      const url = new URL(request.url);
      if (request.method !== "POST") {
        return Response.json({ code: "PARITY_BRIDGE_METHOD" }, { status: 405 });
      }
      const path = coreInboundPath(url.pathname);
      if (!path) {
        return Response.json({ code: "PARITY_BRIDGE_PATH", path: url.pathname }, { status: 404 });
      }
      received.push(url.pathname);
      if (received.length > 100) received.splice(0, received.length - 100);
      if (!target) {
        return Response.json({ code: "PARITY_BRIDGE_NO_TARGET" }, { status: 503 });
      }
      const headers: Record<string, string> = {};
      for (const [name, value] of request.headers.entries()) headers[name] = value;
      const body = Buffer.from(await request.arrayBuffer()).toString("utf8");
      const response = await httpRequest(
        `${target.coreBaseUrl}${path}`,
        {
          method: "POST",
          headers: forwardedHeaders(headers, { clientIp }),
          body,
          timeoutMs,
        },
        {
          ca: target.pki.ca,
          cert: target.pki.client.checkout.cert,
          key: target.pki.client.checkout.key,
          rejectUnauthorized: true,
        },
      );
      const contentType = Array.isArray(response.headers["content-type"])
        ? response.headers["content-type"][0]
        : response.headers["content-type"];
      return new Response(response.bodyText, {
        status: response.status,
        headers: { "content-type": contentType ?? "application/json" },
      });
    },
  });

  const port = server.port ?? options.port ?? 0;
  const baseUrl = `http://${options.hostname ?? "127.0.0.1"}:${port}`;
  return {
    baseUrl,
    inboundBaseUrl: `${baseUrl}/api/v1/inbound`,
    setTarget: (next) => {
      target = next;
    },
    received: () => received.slice(),
    stop: async () => {
      await server.stop(true);
    },
  };
};
