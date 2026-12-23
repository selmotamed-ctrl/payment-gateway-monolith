import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { createUatServer, resolveDbPath, type UatServerInstance } from "../server/index.ts";
import { redactString, redactValue } from "../server/redact.ts";
import { bindGuard } from "../server/session.ts";

let main: UatServerInstance;

beforeAll(() => {
  main = createUatServer({ port: 0, dbPath: ":memory:" });
});

afterAll(() => {
  main.stop();
});

function storeCookie(res: Response): string {
  const header = res.headers.get("set-cookie") ?? "";
  const match = header.match(/uat_sid=([^;]+)/);
  return match ? match[1]! : "";
}

async function bootstrap(base: string): Promise<{ sid: string; csrf: string; body: any }> {
  const res = await fetch(`${base}/api/bootstrap`);
  const body = (await res.json()) as any;
  return {
    sid: storeCookie(res),
    csrf: typeof body?.csrfToken === "string" ? body.csrfToken : "",
    body,
  };
}

function rawRequest(
  port: number,
  options: {
    method?: string;
    path: string;
    headers?: Record<string, string>;
    body?: string;
  },
): Promise<{ status: number; headers: http.IncomingHttpHeaders; body: string }> {
  return new Promise((resolve, reject) => {
    const req = http.request(
      {
        host: "127.0.0.1",
        port,
        method: options.method ?? "GET",
        path: options.path,
        headers: options.headers ?? {},
      },
      (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (chunk: Buffer) => chunks.push(chunk));
        res.on("end", () =>
          resolve({
            status: res.statusCode ?? 0,
            headers: res.headers,
            body: Buffer.concat(chunks).toString("utf8"),
          }),
        );
      },
    );
    req.on("error", reject);
    if (options.body !== undefined) req.write(options.body);
    req.end();
  });
}

describe("UAT server core", () => {
  test("health returns the v2 contract and security headers", async () => {
    const res = await fetch(`${main.url}/api/health`);
    expect(res.status).toBe(200);
    expect(res.headers.get("x-content-type-options")).toBe("nosniff");
    expect(res.headers.get("referrer-policy")).toBe("no-referrer");
    expect(res.headers.get("x-frame-options")).toBe("DENY");
    expect(res.headers.get("cache-control")).toBe("no-store");
    expect(res.headers.get("content-security-policy") ?? "").toContain("frame-ancestors 'none'");
    expect(res.headers.get("access-control-allow-origin")).toBeNull();
    const body = (await res.json()) as any;
    expect(body.ok).toBe(true);
    expect(body.service).toBe("uat-studio");
    expect(body.version).toBe("2.0.0");
    expect(body.schemaVersion).toBe(2);
    expect(body.dbPath).toBe(":memory:");
    expect(typeof body.now).toBe("string");
    expect(body.summary).toEqual({ screens: 42, steps: 18, areas: 18, actions: 3, verifiers: 40 });
  });

  test("bootstrap creates a session cookie with csrf and HttpOnly SameSite=Strict", async () => {
    const res = await fetch(`${main.url}/api/bootstrap`);
    expect(res.status).toBe(200);
    const setCookie = res.headers.get("set-cookie") ?? "";
    expect(setCookie).toContain("uat_sid=");
    expect(setCookie).toContain("HttpOnly");
    expect(setCookie).toContain("SameSite=Strict");
    expect(setCookie).toContain("Path=/");
    expect(setCookie).toContain("Max-Age=2592000");
    const body = (await res.json()) as any;
    expect(typeof body.csrfToken).toBe("string");
    expect(body.csrfToken.length).toBeGreaterThanOrEqual(32);
    expect(body.locale).toBe("en");
    expect(body.progress).toEqual({ visited: [], lastScreen: null });
    expect(body.summary).toBeDefined();
    const sid = storeCookie(res);
    expect(sid.length).toBeGreaterThanOrEqual(12);
    const again = await fetch(`${main.url}/api/bootstrap`, {
      headers: { cookie: `uat_sid=${sid}` },
    });
    const bodyAgain = (await again.json()) as any;
    expect(bodyAgain.csrfToken).toBe(body.csrfToken);
  });

  test("two independent sessions keep separate progress and reset only clears the caller", async () => {
    const a = await bootstrap(main.url);
    const b = await bootstrap(main.url);
    expect(a.sid).not.toBe(b.sid);
    expect(a.csrf).not.toBe(b.csrf);

    const visit = async (s: { sid: string; csrf: string }, screenId: string) =>
      fetch(`${main.url}/api/progress/visit`, {
        method: "POST",
        headers: {
          "content-type": "application/json",
          cookie: `uat_sid=${s.sid}`,
          "x-pg-uat-csrf": s.csrf,
        },
        body: JSON.stringify({ screenId }),
      });
    const progress = async (s: { sid: string }) => {
      const res = await fetch(`${main.url}/api/progress`, {
        headers: { cookie: `uat_sid=${s.sid}` },
      });
      return { status: res.status, body: (await res.json()) as any };
    };

    expect((await visit(a, "home")).status).toBe(200);
    expect((await progress(a)).body.visited).toEqual(["home"]);
    expect((await progress(a)).body.lastScreen).toBe("home");
    expect((await progress(b)).body.visited).toEqual([]);
    expect((await progress(b)).body.lastScreen).toBeNull();

    expect((await visit(b, "notes")).status).toBe(200);
    const resetA = await fetch(`${main.url}/api/progress/reset`, {
      method: "POST",
      headers: { cookie: `uat_sid=${a.sid}`, "x-pg-uat-csrf": a.csrf },
    });
    expect(resetA.status).toBe(200);
    expect((await resetA.json()) as any).toEqual({ ok: true });
    expect((await progress(a)).body).toEqual({ visited: [], lastScreen: null });
    expect((await progress(b)).body).toEqual({ visited: ["notes"], lastScreen: "notes" });
  });

  test("missing session returns 401 UAT_SESSION_REQUIRED", async () => {
    for (const pathName of ["/api/progress", "/api/catalog"]) {
      const res = await fetch(`${main.url}${pathName}`);
      expect(res.status).toBe(401);
      expect(((await res.json()) as any).code).toBe("UAT_SESSION_REQUIRED");
    }
    const res = await fetch(`${main.url}/api/progress/reset`, { method: "POST" });
    expect(res.status).toBe(401);
    expect(((await res.json()) as any).code).toBe("UAT_SESSION_REQUIRED");
  });

  test("missing or bad CSRF returns 403 UAT_CSRF_INVALID", async () => {
    const s = await bootstrap(main.url);
    const cases: Array<Record<string, string>> = [
      { cookie: `uat_sid=${s.sid}` },
      { cookie: `uat_sid=${s.sid}`, "x-pg-uat-csrf": "wrong-csrf" },
    ];
    for (const headers of cases) {
      const res = await fetch(`${main.url}/api/progress/visit`, {
        method: "POST",
        headers: { ...headers, "content-type": "application/json" },
        body: JSON.stringify({ screenId: "home" }),
      });
      expect(res.status).toBe(403);
      expect(((await res.json()) as any).code).toBe("UAT_CSRF_INVALID");
    }
  });

  test("cross-site origin is refused and allowed localhost origin passes", async () => {
    const s = await bootstrap(main.url);
    const baseHeaders = {
      cookie: `uat_sid=${s.sid}`,
      "x-pg-uat-csrf": s.csrf,
      "content-type": "application/json",
    };
    const evil = await fetch(`${main.url}/api/progress/visit`, {
      method: "POST",
      headers: { ...baseHeaders, origin: "http://evil.example" },
      body: JSON.stringify({ screenId: "home" }),
    });
    expect(evil.status).toBe(403);
    expect(((await evil.json()) as any).code).toBe("UAT_ORIGIN_FORBIDDEN");

    const evilSite = await fetch(`${main.url}/api/progress/visit`, {
      method: "POST",
      headers: { ...baseHeaders, "sec-fetch-site": "cross-site" },
      body: JSON.stringify({ screenId: "home" }),
    });
    expect(evilSite.status).toBe(403);
    expect(((await evilSite.json()) as any).code).toBe("UAT_ORIGIN_FORBIDDEN");

    const okRes = await fetch(`${main.url}/api/progress/visit`, {
      method: "POST",
      headers: { ...baseHeaders, origin: main.url },
      body: JSON.stringify({ screenId: "home" }),
    });
    expect(okRes.status).toBe(200);
    expect(((await okRes.json()) as any).ok).toBe(true);
  });

  test("host not in allowlist returns 421 UAT_HOST_NOT_ALLOWED", async () => {
    const res = await rawRequest(Number(new URL(main.url).port), {
      path: "/api/bootstrap",
      headers: { Host: "evil.example" },
    });
    expect(res.status).toBe(421);
    expect((JSON.parse(res.body) as any).code).toBe("UAT_HOST_NOT_ALLOWED");
  });

  test("progress visit and reset lifecycle validates screenId", async () => {
    const s = await bootstrap(main.url);
    const headers = {
      cookie: `uat_sid=${s.sid}`,
      "x-pg-uat-csrf": s.csrf,
      "content-type": "application/json",
    };
    for (const bad of [
      {},
      { screenId: "" },
      { screenId: "   " },
      { screenId: "x".repeat(121) },
      { screenId: 7 },
    ]) {
      const res = await fetch(`${main.url}/api/progress/visit`, {
        method: "POST",
        headers,
        body: JSON.stringify(bad),
      });
      expect(res.status).toBe(400);
      expect(((await res.json()) as any).code).toBe("INVALID_REQUEST");
    }
    const v1 = await fetch(`${main.url}/api/progress/visit`, {
      method: "POST",
      headers,
      body: JSON.stringify({ screenId: "case-a-step-1" }),
    });
    expect(v1.status).toBe(200);
    expect((await v1.json()) as any).toEqual({ ok: true });
    const v2 = await fetch(`${main.url}/api/progress/visit`, {
      method: "POST",
      headers,
      body: JSON.stringify({ screenId: "notes" }),
    });
    expect(v2.status).toBe(200);
    const p = await fetch(`${main.url}/api/progress`, {
      headers: { cookie: `uat_sid=${s.sid}` },
    });
    const pBody = (await p.json()) as any;
    expect(pBody.visited).toEqual(["case-a-step-1", "notes"]);
    expect(pBody.lastScreen).toBe("notes");
    const reset = await fetch(`${main.url}/api/progress/reset`, {
      method: "POST",
      headers: { cookie: `uat_sid=${s.sid}`, "x-pg-uat-csrf": s.csrf },
    });
    expect(reset.status).toBe(200);
    expect((await reset.json()) as any).toEqual({ ok: true });
    const after = await fetch(`${main.url}/api/progress`, {
      headers: { cookie: `uat_sid=${s.sid}` },
    });
    expect(await after.json()).toEqual({ visited: [], lastScreen: null });
  });

  test("catalog and progress endpoints require session and return catalog contract", async () => {
    const s = await bootstrap(main.url);
    const cat = await fetch(`${main.url}/api/catalog`, {
      headers: { cookie: `uat_sid=${s.sid}` },
    });
    expect(cat.status).toBe(200);
    const body = (await cat.json()) as any;
    expect(body.summary).toEqual({ screens: 42, steps: 18, areas: 18, actions: 3, verifiers: 40 });
    expect(body.screens.length).toBe(42);
    expect(body.areas.length).toBe(18);
    expect(body.screens.some((screen: any) => screen.path === "/")).toBe(true);
    expect(body.screens.filter((screen: any) => screen.id.startsWith("case-b")).map((screen: any) => screen.path)).toEqual([
      "/case-b", "/case-b/0", "/case-b/1", "/case-b/2", "/case-b/3", "/case-b/4",
    ]);
    expect(body.areas.some((area: any) => area.id === "A13")).toBe(true);
  });

  test("static serving falls back to index.html and rejects traversal", async () => {
    const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-l5-dist-"));
    try {
      fs.writeFileSync(
        path.join(tempDir, "index.html"),
        "<!doctype html><title>wall</title><div id=app>wall</div>",
      );
      const webRoot = path.join(tempDir, "client");
      fs.mkdirSync(webRoot);
      fs.writeFileSync(path.join(webRoot, "app.js"), "console.log('wall');");
      const instance = createUatServer({ port: 0, dbPath: ":memory:", distDir: tempDir });
      try {
        const route = await fetch(`${instance.url}/case-a/7`);
        expect(route.status).toBe(200);
        expect(route.headers.get("content-type") ?? "").toContain("text/html");
        expect(await route.text()).toContain("id=app");
        const asset = await fetch(`${instance.url}/client/app.js`);
        expect(asset.status).toBe(200);
        expect(asset.headers.get("content-type") ?? "").toContain("application/javascript");
        expect(await asset.text()).toContain("console.log");
        const head = await fetch(`${instance.url}/notes`, { method: "HEAD" });
        expect(head.status).toBe(200);
        expect(await head.text()).toBe("");
        const traversal = await rawRequest(Number(new URL(instance.url).port), {
          path: "/%2e%2e%2fsecret.txt",
        });
        expect(traversal.status).toBe(400);
        const nulPath = await rawRequest(Number(new URL(instance.url).port), {
          path: "/%00notes",
        });
        expect(nulPath.status).toBe(400);
        const missing = await fetch(`${instance.url}/assets/missing.js`);
        expect(missing.status).toBe(404);
      } finally {
        instance.stop();
      }
    } finally {
      fs.rmSync(tempDir, { recursive: true, force: true });
    }
    const emptyDir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-l5-empty-"));
    try {
      const instance = createUatServer({ port: 0, dbPath: ":memory:", distDir: emptyDir });
      try {
        const res = await fetch(`${instance.url}/`);
        expect(res.status).toBe(503);
        const body = (await res.json()) as any;
        expect(body.code).toBe("UAT_SPA_NOT_BUILT");
        expect(body.message).toBe("Run bun run build first.");
      } finally {
        instance.stop();
      }
    } finally {
      fs.rmSync(emptyDir, { recursive: true, force: true });
    }
  });

  test("resolveDbPath resolution order and live UAT_DB_PATH health", async () => {
    const saved = process.env.UAT_DB_PATH;
    const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "uat-l5-db-"));
    const tempDb = path.join(tempDir, "uat-live.sqlite");
    try {
      process.env.UAT_DB_PATH = "/env.sqlite";
      expect(resolveDbPath("/explicit.sqlite")).toBe("/explicit.sqlite");
      expect(resolveDbPath(undefined)).toBe("/env.sqlite");
      expect(resolveDbPath("")).toBe("/env.sqlite");
      process.env.UAT_DB_PATH = "";
      expect(resolveDbPath(undefined)).toBe("/var/lib/pg-uat/uat-studio.sqlite");
      delete process.env.UAT_DB_PATH;
      expect(resolveDbPath(undefined)).toBe("/var/lib/pg-uat/uat-studio.sqlite");

      process.env.UAT_DB_PATH = tempDb;
      const instance = createUatServer({ port: 0 });
      try {
        const res = await fetch(`${instance.url}/api/health`);
        expect(res.status).toBe(200);
        const body = (await res.json()) as any;
        expect(body.dbPath).toBe(tempDb);
      } finally {
        instance.stop();
      }
    } finally {
      if (saved === undefined) delete process.env.UAT_DB_PATH;
      else process.env.UAT_DB_PATH = saved;
      fs.rmSync(tempDir, { recursive: true, force: true });
    }
  });
});

describe("redaction and bind guard", () => {
  test("redaction matrix matches the exact gate-02 input and object rules", () => {
    const input =
      "Authorization: Bearer sk_live_SUPERSECRET123 password=hunter2 token=tok123 cookie=sess-abc userId=1 key=0123456789abcdef0123456789abcdef pg_test_ABCdef123 eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnopqrstuvwxyz";
    const redacted = redactString(input);
    for (const secret of [
      "sk_live_SUPERSECRET123",
      "hunter2",
      "tok123",
      "sess-abc",
      "0123456789abcdef",
      "pg_test_ABCdef123",
      "eyJhbGci",
    ]) {
      expect(redacted).not.toContain(secret);
    }
    expect(redacted).toContain("userId=1");
    for (const keep of [
      "PA-MXVMDH1X-9D1A69552A",
      "AML-00021565",
      "0192f6a0-1111-7111-8111-111111111111",
      "sbx_KG4YmKILT2qFVzCW",
      "/pay/sbx_KG4YmKILT2qFVzCW",
      "125.0000",
    ]) {
      expect(redactString(keep)).toContain(keep);
    }
    const obj = redactValue({
      password: "pw-value",
      nested: {
        testToken: "pg_test_NESTED",
        authorization: "Bearer abcdefghijk",
        cookie: "sid-value",
        keep: "ok",
      },
      csrfToken: "csrf-value",
      apiKey: "k-value",
    });
    const text = JSON.stringify(obj);
    for (const secret of [
      "pw-value",
      "pg_test_NESTED",
      "abcdefghijk",
      "csrf-value",
      "sid-value",
      "k-value",
    ]) {
      expect(text).not.toContain(secret);
    }
    expect(text).toContain("ok");
    const cyc: Record<string, unknown> = { secret: "cycle-secret" };
    cyc.self = cyc;
    expect(() => redactValue(cyc)).not.toThrow();
  });

  test("bindGuard refuses non-loopback without env and accepts with env + allowed host", () => {
    const savedAllow = process.env.UAT_ALLOW_NON_LOOPBACK;
    const savedHosts = process.env.UAT_ALLOWED_HOSTS;
    delete process.env.UAT_ALLOW_NON_LOOPBACK;
    delete process.env.UAT_ALLOWED_HOSTS;
    try {
      expect(bindGuard("127.0.0.1")).toEqual({ ok: true });
      expect(bindGuard("localhost")).toEqual({ ok: true });
      expect(bindGuard("::1")).toEqual({ ok: true });
      const refused = bindGuard("0.0.0.0");
      expect(refused.ok).toBe(false);
      if (!refused.ok) {
        expect(refused.message).toBe(
          "UAT refuses to bind a non-loopback host without UAT_ALLOW_NON_LOOPBACK=true and UAT_ALLOWED_HOSTS",
        );
      }
      process.env.UAT_ALLOW_NON_LOOPBACK = "true";
      process.env.UAT_ALLOWED_HOSTS = "127.0.0.1,0.0.0.0";
      expect(bindGuard("0.0.0.0")).toEqual({ ok: true });
      process.env.UAT_ALLOWED_HOSTS = "127.0.0.1";
      expect(bindGuard("0.0.0.0").ok).toBe(false);
      delete process.env.UAT_ALLOW_NON_LOOPBACK;
      process.env.UAT_ALLOWED_HOSTS = "0.0.0.0";
      expect(bindGuard("0.0.0.0").ok).toBe(false);
    } finally {
      if (savedAllow === undefined) delete process.env.UAT_ALLOW_NON_LOOPBACK;
      else process.env.UAT_ALLOW_NON_LOOPBACK = savedAllow;
      if (savedHosts === undefined) delete process.env.UAT_ALLOWED_HOSTS;
      else process.env.UAT_ALLOWED_HOSTS = savedHosts;
    }
  });
});
