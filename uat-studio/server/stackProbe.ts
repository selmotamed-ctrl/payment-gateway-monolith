import net from "node:net";
import type { StackUrls } from "./db.ts";

export type ProbeKind = "HTTP_HEALTH" | "HTTP_PORTAL" | "TCP_MTLS" | "TCP_INFRA";

export interface ServiceProbeResult {
  id: string;
  label: string;
  url: string;
  kind: ProbeKind;
  reachable: boolean;
  httpStatus?: number;
  latencyMs: number;
  detail: string;
}

export interface StackProbeSummaryCounts {
  total: number;
  reachable: number;
  unreachable: number;
  byKind: Record<ProbeKind, { total: number; reachable: number }>;
}

export interface StackProbeReport {
  checkedAt: string;
  timeoutMs: number;
  services: ServiceProbeResult[];
  summaryCounts: StackProbeSummaryCounts;
}

function joinUrlPath(baseUrl: string, suffix: string): string {
  const trimmed = baseUrl.replace(/\/+$/, "");
  return `${trimmed}${suffix}`;
}

function parseHostPort(urlString: string): { host: string; port: number } | null {
  try {
    const parsed = new URL(urlString);
    const host = parsed.hostname;
    if (!host) return null;
    const port = parsed.port
      ? Number(parsed.port)
      : parsed.protocol === "https:"
        ? 443
        : 80;
    if (!Number.isInteger(port) || port <= 0 || port > 65535) return null;
    return { host, port };
  } catch {
    return null;
  }
}

function formatErrorDetail(err: unknown, timeoutMs: number): string {
  if (err instanceof Error) {
    if (err.name === "AbortError" || err.message.toLowerCase().includes("abort")) {
      return `Timeout after ${timeoutMs}ms`;
    }
    const code = (err as NodeJS.ErrnoException).code;
    if (code === "ECONNREFUSED") return "Connection refused";
    if (code === "ENOTFOUND") return "Host not found";
    if (code === "ETIMEDOUT") return `Timeout after ${timeoutMs}ms`;
    if (code === "EHOSTUNREACH") return "Host unreachable";
    return code ? `${code}: ${err.message}` : err.message;
  }
  return String(err);
}

async function probeHttp(
  id: string,
  label: string,
  targetUrl: string,
  kind: "HTTP_HEALTH" | "HTTP_PORTAL",
  timeoutMs: number,
  preferHead: boolean,
): Promise<ServiceProbeResult> {
  const startedAt = performance.now();
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);

  try {
    let response = await fetch(targetUrl, {
      method: preferHead ? "HEAD" : "GET",
      signal: controller.signal,
      redirect: "manual",
    });

    if (preferHead && (response.status === 405 || response.status === 501)) {
      response = await fetch(targetUrl, {
        method: "GET",
        signal: controller.signal,
        redirect: "manual",
      });
    }

    const latencyMs = Math.max(0, Math.round(performance.now() - startedAt));
    const status = response.status;
    // Consider 2xx and 3xx reachable; for HTTP_PORTAL also treat 401/403 as server reachable.
    const reachable =
      kind === "HTTP_HEALTH"
        ? status >= 200 && status < 400
        : status >= 200 && status < 500;

    let detail = `HTTP ${status}`;
    if (kind === "HTTP_HEALTH" && status >= 200 && status < 300) {
      try {
        const text = (await response.text()).trim();
        if (text.length > 0 && text.length <= 160) {
          detail = `HTTP ${status} — ${text}`;
        } else {
          detail = `HTTP ${status} OK`;
        }
      } catch {
        detail = `HTTP ${status} OK`;
      }
    } else if (status >= 300 && status < 400) {
      detail = `HTTP ${status} Redirect`;
    }

    return {
      id,
      label,
      url: targetUrl,
      kind,
      reachable,
      httpStatus: status,
      latencyMs,
      detail,
    };
  } catch (err) {
    const latencyMs = Math.max(0, Math.round(performance.now() - startedAt));
    return {
      id,
      label,
      url: targetUrl,
      kind,
      reachable: false,
      latencyMs,
      detail: formatErrorDetail(err, timeoutMs),
    };
  } finally {
    clearTimeout(timer);
  }
}

function probeTcp(
  id: string,
  label: string,
  displayUrl: string,
  host: string,
  port: number,
  kind: "TCP_MTLS" | "TCP_INFRA",
  timeoutMs: number,
): Promise<ServiceProbeResult> {
  const startedAt = performance.now();

  return new Promise<ServiceProbeResult>((resolve) => {
    let settled = false;
    const socket = net.createConnection({ host, port });

    const finish = (reachable: boolean, detail: string) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      socket.removeAllListeners();
      socket.destroy();
      const latencyMs = Math.max(0, Math.round(performance.now() - startedAt));
      resolve({
        id,
        label,
        url: displayUrl,
        kind,
        reachable,
        latencyMs,
        detail,
      });
    };

    const timer = setTimeout(() => {
      finish(false, `Timeout after ${timeoutMs}ms`);
    }, timeoutMs);

    socket.once("connect", () => {
      const note =
        kind === "TCP_MTLS"
          ? `TCP ${host}:${port} listening (TLS/mTLS endpoint)`
          : `TCP ${host}:${port} reachable`;
      finish(true, note);
    });

    socket.once("error", (err) => {
      finish(false, formatErrorDetail(err, timeoutMs));
    });
  });
}

async function probeTcpFromUrl(
  id: string,
  label: string,
  url: string,
  kind: "TCP_MTLS" | "TCP_INFRA",
  timeoutMs: number,
): Promise<ServiceProbeResult> {
  const parsed = parseHostPort(url);
  if (!parsed) {
    return {
      id,
      label,
      url,
      kind,
      reachable: false,
      latencyMs: 0,
      detail: `Invalid URL: ${url}`,
    };
  }
  return probeTcp(id, label, url, parsed.host, parsed.port, kind, timeoutMs);
}

export async function probeStack(
  urls: StackUrls,
  timeoutMs = 2500,
): Promise<StackProbeReport> {
  const safeTimeout = Math.max(250, Math.min(15000, Math.trunc(timeoutMs)));

  const probes: Array<Promise<ServiceProbeResult>> = [
    // Edge BFF APIs (/health)
    probeHttp("adminApi", "Admin BFF API", joinUrlPath(urls.adminApi, "/health"), "HTTP_HEALTH", safeTimeout, false),
    probeHttp("merchantApi", "Merchant BFF API", joinUrlPath(urls.merchantApi, "/health"), "HTTP_HEALTH", safeTimeout, false),
    probeHttp("checkoutApi", "Checkout BFF API", joinUrlPath(urls.checkoutApi, "/health"), "HTTP_HEALTH", safeTimeout, false),
    probeHttp("fakeRailsApi", "Fake Rails API", joinUrlPath(urls.fakeRailsApi, "/health"), "HTTP_HEALTH", safeTimeout, false),

    // mTLS Core & Daemons (TCP reachability)
    probeTcpFromUrl("coreLive", "Core Live (mTLS)", urls.coreLive, "TCP_MTLS", safeTimeout),
    probeTcpFromUrl("coreSandbox", "Core Sandbox (mTLS)", urls.coreSandbox, "TCP_MTLS", safeTimeout),
    probeTcpFromUrl("objectStorage", "Object Storage Daemon (mTLS)", urls.objectStorage, "TCP_MTLS", safeTimeout),
    probeTcpFromUrl("backupDaemon", "Backup Daemon (mTLS)", urls.backupDaemon, "TCP_MTLS", safeTimeout),

    // Infrastructure (TCP + MailDev HTTP)
    probeTcp(
      "postgres",
      "PostgreSQL 18",
      `tcp://${urls.postgresHost}:${urls.postgresPort}`,
      urls.postgresHost,
      urls.postgresPort,
      "TCP_INFRA",
      safeTimeout,
    ),
    probeTcp(
      "redis",
      "Redis",
      `tcp://${urls.redisHost}:${urls.redisPort}`,
      urls.redisHost,
      urls.redisPort,
      "TCP_INFRA",
      safeTimeout,
    ),
    probeHttp("maildev", "MailDev Web UI", joinUrlPath(urls.maildev, "/"), "HTTP_PORTAL", safeTimeout, true),

    // Frontend Portals (optional dev/preview servers)
    probeHttp("adminFront", "Admin Portal UI", joinUrlPath(urls.adminFront, "/"), "HTTP_PORTAL", safeTimeout, true),
    probeHttp("merchantFront", "Merchant Portal UI", joinUrlPath(urls.merchantFront, "/"), "HTTP_PORTAL", safeTimeout, true),
    probeHttp("checkoutFront", "Checkout Portal UI", joinUrlPath(urls.checkoutFront, "/"), "HTTP_PORTAL", safeTimeout, true),
    probeHttp("fakeRailsFront", "Fake Rails Tester UI", joinUrlPath(urls.fakeRailsFront, "/"), "HTTP_PORTAL", safeTimeout, true),
  ];

  const services = await Promise.all(probes);

  const byKind: Record<ProbeKind, { total: number; reachable: number }> = {
    HTTP_HEALTH: { total: 0, reachable: 0 },
    HTTP_PORTAL: { total: 0, reachable: 0 },
    TCP_MTLS: { total: 0, reachable: 0 },
    TCP_INFRA: { total: 0, reachable: 0 },
  };

  let reachable = 0;
  for (const svc of services) {
    byKind[svc.kind].total += 1;
    if (svc.reachable) {
      reachable += 1;
      byKind[svc.kind].reachable += 1;
    }
  }

  return {
    checkedAt: new Date().toISOString(),
    timeoutMs: safeTimeout,
    services,
    summaryCounts: {
      total: services.length,
      reachable,
      unreachable: services.length - reachable,
      byKind,
    },
  };
}
