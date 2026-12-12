/**
 * Small HTTP client shared by the parity runners.
 *
 * The edge launcher owns child processes; this module only speaks HTTP. It uses `node:http`
 * and `node:https` rather than `fetch` so the core replay can present the client certificate
 * the Rust and TS cores require. It works under Bun and Node without extra dependencies.
 *
 * Guard rails:
 * - read replay calls {@link assertReadOnlyMethod} before every request;
 * - {@link sameDatabase} and {@link assertDistinctDatabases} keep a write run away from the
 *   source database and from a database diff of a database against itself.
 */

import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import { URL } from "node:url";

export interface TlsMaterial {
  /** PEM CA bundle path. */
  ca?: string;
  /** PEM client certificate path. */
  cert?: string;
  /** PEM client key path. */
  key?: string;
  /** Verify the server certificate (default true; `--insecure` sets false). */
  rejectUnauthorized?: boolean;
}

export interface HttpRequestOptions {
  method?: string;
  headers?: Record<string, string>;
  body?: string;
  timeoutMs?: number;
}

export interface HttpResponse {
  status: number;
  headers: Record<string, string | string[]>;
  body: Buffer;
  bodyText: string;
}

export interface LoadedTls {
  ca?: Buffer;
  cert?: Buffer;
  key?: Buffer;
  rejectUnauthorized: boolean;
}

const DEFAULT_TIMEOUT_MS = 30_000;

/** Methods the read replayer may send. Anything else is a write-run concern. */
export const READ_ONLY_METHODS = ["GET", "HEAD"] as const;

export const assertReadOnlyMethod = (method: string): void => {
  const upper = method.toUpperCase();
  if (!(READ_ONLY_METHODS as readonly string[]).includes(upper)) {
    throw new Error(
      `PARITY_READ_ONLY_VIOLATION: ${upper} is not allowed in a read replay; ` +
        "use tools/parity/write-replay.ts for mutations",
    );
  }
};

const readPem = (label: string, file: string): Buffer => {
  try {
    return fs.readFileSync(file);
  } catch (error) {
    throw new Error(`PARITY_TLS_${label.toUpperCase()}_UNREADABLE: ${file}: ${(error as Error).message}`);
  }
};

/**
 * Read the TLS files. Relative paths are resolved by the caller; this function only reads.
 */
export const loadTlsMaterial = (material: TlsMaterial | undefined): LoadedTls | undefined => {
  if (!material) return undefined;
  const ca = material.ca ? readPem("ca", material.ca) : undefined;
  const cert = material.cert ? readPem("cert", material.cert) : undefined;
  const key = material.key ? readPem("key", material.key) : undefined;
  if ((cert && !key) || (!cert && key)) {
    throw new Error("PARITY_TLS_INCOMPLETE: client cert and key must be supplied together");
  }
  return {
    ...(ca ? { ca } : {}),
    ...(cert && key ? { cert, key } : {}),
    rejectUnauthorized: material.rejectUnauthorized ?? true,
  };
};

/** Redact the password of a connection or service URL for logs and reports. */
export const redactUrl = (url: string): string => {
  try {
    const parsed = new URL(url);
    if (parsed.password) parsed.password = "***";
    return parsed.toString();
  } catch {
    return "<invalid url>";
  }
};

/**
 * Database identity: host, port and database name. Query parameters (TLS mode, startup options)
 * do not change which data is written, so they are ignored.
 */
export const databaseIdentity = (url: string): string => {
  const parsed = new URL(url);
  const protocol = parsed.protocol === "postgres:" ? "postgresql:" : parsed.protocol;
  if (protocol !== "postgresql:") {
    throw new Error(`PARITY_DATABASE_URL_INVALID: expected postgresql://, got ${parsed.protocol}`);
  }
  const port = parsed.port.length > 0 ? parsed.port : "5432";
  const database = decodeURIComponent(parsed.pathname.replace(/^\/+/, ""));
  if (database.length === 0) {
    throw new Error("PARITY_DATABASE_URL_INVALID: the URL has no database name");
  }
  return `${parsed.hostname.toLowerCase()}:${port}/${database}`;
};

export const sameDatabase = (left: string, right: string): boolean =>
  databaseIdentity(left) === databaseIdentity(right);

export interface DatabaseGuardOptions {
  a: string;
  b: string;
  /** Optional source database that must never be a target. */
  source?: string;
}

/**
 * Refuse to run a dual-database operation that could mutate the source or compare a database
 * with itself. Returns the redacted identities for the report.
 */
export const assertDistinctDatabases = (
  options: DatabaseGuardOptions,
): { a: string; b: string; source?: string } => {
  const a = databaseIdentity(options.a);
  const b = databaseIdentity(options.b);
  if (a === b) {
    throw new Error(
      `PARITY_DATABASE_SAME: both sides point at ${a}; dual-DB parity needs two databases`,
    );
  }
  if (options.source) {
    const source = databaseIdentity(options.source);
    if (a === source || b === source) {
      throw new Error(
        `PARITY_SOURCE_DATABASE_REFUSED: one side points at the source database ${source}; ` +
          "restore the fixture into two scratch databases first",
      );
    }
  }
  return {
    a,
    b,
    ...(options.source ? { source: databaseIdentity(options.source) } : {}),
  };
};

const collectHeaders = (headers: http.IncomingHttpHeaders): Record<string, string | string[]> => {
  const out: Record<string, string | string[]> = {};
  for (const [name, value] of Object.entries(headers)) {
    if (value === undefined) continue;
    const key = name.toLowerCase();
    if (key === "set-cookie" && Array.isArray(value)) {
      out[key] = value.length === 1 ? value[0]! : value;
    } else {
      out[key] = value;
    }
  }
  return out;
};

/**
 * One HTTP request. `url` must be absolute. Redirects are never followed: a parity case must
 * assert the redirect it expects, not silently arrive at another route.
 */
export const httpRequest = (
  url: string,
  options: HttpRequestOptions = {},
  tls?: TlsMaterial,
): Promise<HttpResponse> => {
  const parsed = new URL(url);
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return Promise.reject(
      new Error(`PARITY_URL_INVALID: ${url} must be http:// or https://`),
    );
  }
  const loaded = loadTlsMaterial(tls);
  const transport = parsed.protocol === "https:" ? https : http;
  const body = options.body;
  const headers: Record<string, string> = { ...(options.headers ?? {}) };
  if (body !== undefined) {
    headers["content-length"] ??= String(Buffer.byteLength(body));
  }
  const requestOptions: https.RequestOptions = {
    method: options.method ?? "GET",
    headers,
    // No automatic retries and no redirect following.
    ...(loaded ? { ...loaded } : {}),
  };

  return new Promise<HttpResponse>((resolve, reject) => {
    const request = transport.request(parsed, requestOptions, (response) => {
      const chunks: Buffer[] = [];
      response.on("data", (chunk: Buffer) => chunks.push(chunk));
      response.on("end", () => {
        const buffer = Buffer.concat(chunks);
        resolve({
          status: response.statusCode ?? 0,
          headers: collectHeaders(response.headers),
          body: buffer,
          bodyText: buffer.toString("utf8"),
        });
      });
      response.on("error", (error) => reject(error));
    });
    request.setTimeout(options.timeoutMs ?? DEFAULT_TIMEOUT_MS, () => {
      request.destroy(new Error(`PARITY_REQUEST_TIMEOUT: ${parsed.pathname} after ${options.timeoutMs ?? DEFAULT_TIMEOUT_MS} ms`));
    });
    request.on("error", (error) => reject(error));
    if (body !== undefined) request.write(body);
    request.end();
  });
};

/** Tolerantly parse a JSON response body; returns the raw text when it is not JSON. */
export const parseJsonBody = (response: HttpResponse): unknown => {
  const text = response.bodyText;
  if (text.trim().length === 0) return null;
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
};

/** True when the URL is HTTPS; the core replay needs client material for that. */
export const isHttps = (url: string): boolean => {
  try {
    return new URL(url).protocol === "https:";
  } catch {
    return false;
  }
};
