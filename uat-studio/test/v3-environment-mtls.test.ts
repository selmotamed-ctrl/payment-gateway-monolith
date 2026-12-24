import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import https from "node:https";
import os from "node:os";
import path from "node:path";
import { createUatServer, type UatServerInstance } from "../server/index.ts";

const ENV_KEYS = [
  "CREDENTIALS_DIRECTORY",
  "UAT_RUNNER_OBJECT_STORAGE_URL",
  "UAT_ADMIN_API",
  "UAT_MERCHANT_API",
  "UAT_CHECKOUT_API",
  "UAT_ADMIN_PORTAL_URL",
  "UAT_MERCHANT_PORTAL_URL",
  "UAT_CHECKOUT_PORTAL_URL",
  "UAT_FAKE_RAILS_PORTAL_URL",
] as const;

const savedEnv: Partial<Record<(typeof ENV_KEYS)[number], string | undefined>> = {};

interface Session {
  cookie: string;
  csrf: string;
}

async function boot(): Promise<{ instance: UatServerInstance; session: Session }> {
  const instance = createUatServer({ port: 0, dbPath: ":memory:" });
  const host = new URL(instance.url).host;
  const res = await fetch(`${instance.url}/api/bootstrap`, { headers: { host } });
  const cookie = (res.headers.get("set-cookie") ?? "").split(";")[0] ?? "";
  const body = (await res.json()) as { csrfToken: string };
  return { instance, session: { cookie, csrf: body.csrfToken } };
}

async function fetchEnvironment(instance: UatServerInstance, session: Session): Promise<any> {
  const res = await fetch(`${instance.url}/api/v3/environment`, {
    headers: {
      host: new URL(instance.url).host,
      accept: "application/json",
      cookie: session.cookie,
      "x-pg-uat-csrf": session.csrf,
    },
  });
  expect(res.status).toBe(200);
  return res.json();
}

function openssl(args: string[], cwd: string): void {
  execFileSync("openssl", args, { cwd, stdio: "ignore" });
}

describe("v3 environment diagnostics mTLS object-storage probe", () => {
  let tempRoot = "";
  let credsDir = "";
  let httpStub: ReturnType<typeof Bun.serve> | null = null;
  let mtlsServer: https.Server | null = null;

  beforeAll(async () => {
    tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "uat-v3-mtls-"));
    credsDir = path.join(tempRoot, "credentials");
    fs.mkdirSync(credsDir);

    openssl(
      [
        "req",
        "-x509",
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:prime256v1",
        "-nodes",
        "-keyout",
        "ca.key",
        "-out",
        "ca.crt",
        "-days",
        "2",
        "-subj",
        "/CN=UAT mTLS Test CA",
      ],
      tempRoot,
    );
    fs.writeFileSync(
      path.join(tempRoot, "san.cnf"),
      [
        "[req]",
        "distinguished_name=dn",
        "[dn]",
        "[v3]",
        "subjectAltName=IP:127.0.0.1",
        "basicConstraints=CA:FALSE",
        "keyUsage=digitalSignature,keyEncipherment",
        "extendedKeyUsage=serverAuth",
      ].join("\n"),
    );
    openssl(
      [
        "req",
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:prime256v1",
        "-nodes",
        "-keyout",
        "server.key",
        "-out",
        "server.csr",
        "-subj",
        "/CN=127.0.0.1",
      ],
      tempRoot,
    );
    openssl(
      [
        "x509",
        "-req",
        "-in",
        "server.csr",
        "-CA",
        "ca.crt",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-out",
        "server.crt",
        "-days",
        "2",
        "-extfile",
        "san.cnf",
        "-extensions",
        "v3",
      ],
      tempRoot,
    );
    openssl(
      [
        "req",
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:prime256v1",
        "-nodes",
        "-keyout",
        "client.key",
        "-out",
        "client.csr",
        "-subj",
        "/CN=object-storage-live-client",
      ],
      tempRoot,
    );
    openssl(
      [
        "x509",
        "-req",
        "-in",
        "client.csr",
        "-CA",
        "ca.crt",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-out",
        "client.crt",
        "-days",
        "2",
      ],
      tempRoot,
    );

    fs.copyFileSync(path.join(tempRoot, "client.crt"), path.join(credsDir, "obj-live-client-cert"));
    fs.copyFileSync(path.join(tempRoot, "client.key"), path.join(credsDir, "obj-live-client-key"));
    fs.copyFileSync(path.join(tempRoot, "ca.crt"), path.join(credsDir, "tls-ca"));

    mtlsServer = https.createServer(
      {
        key: fs.readFileSync(path.join(tempRoot, "server.key")),
        cert: fs.readFileSync(path.join(tempRoot, "server.crt")),
        ca: fs.readFileSync(path.join(tempRoot, "ca.crt")),
        requestCert: true,
        rejectUnauthorized: true,
      },
      (req, res) => {
        if (req.method === "GET" && req.url === "/v1/health") {
          res.writeHead(200, { "content-type": "application/json" });
          res.end(JSON.stringify({ ok: true, mode: "FS_LOCAL" }));
          return;
        }
        res.writeHead(404, { "content-type": "application/json" });
        res.end("{}");
      },
    );
    await new Promise<void>((resolve) => mtlsServer!.listen(0, "127.0.0.1", resolve));
    const mtlsPort = (mtlsServer.address() as { port: number }).port;

    httpStub = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch: () => new Response("ok", { status: 200 }),
    });
    const httpUrl = `http://127.0.0.1:${httpStub.port}`;

    for (const key of ENV_KEYS) savedEnv[key] = process.env[key];
    process.env.CREDENTIALS_DIRECTORY = credsDir;
    process.env.UAT_RUNNER_OBJECT_STORAGE_URL = `https://127.0.0.1:${mtlsPort}`;
    process.env.UAT_ADMIN_API = httpUrl;
    process.env.UAT_MERCHANT_API = httpUrl;
    process.env.UAT_CHECKOUT_API = httpUrl;
    process.env.UAT_ADMIN_PORTAL_URL = httpUrl;
    process.env.UAT_MERCHANT_PORTAL_URL = httpUrl;
    process.env.UAT_CHECKOUT_PORTAL_URL = httpUrl;
    process.env.UAT_FAKE_RAILS_PORTAL_URL = httpUrl;
  });

  afterAll(async () => {
    for (const key of ENV_KEYS) {
      if (savedEnv[key] === undefined) delete process.env[key];
      else process.env[key] = savedEnv[key];
    }
    if (httpStub) httpStub.stop(true);
    if (mtlsServer) {
      await new Promise<void>((resolve) => mtlsServer!.close(() => resolve()));
    }
    if (tempRoot) fs.rmSync(tempRoot, { recursive: true, force: true });
  });

  test("object storage probe presents the Live client certificate and reads health 200", async () => {
    const { instance, session } = await boot();
    try {
      const env = await fetchEnvironment(instance, session);
      const storage = env.probes.find((probe: any) => probe.id === "object-storage");
      expect(storage).toBeTruthy();
      expect(storage.ok).toBe(true);
      expect(storage.status).toBe(200);
      expect(storage.detail).toBe("health ok (FS_LOCAL)");
      expect(storage.url).toBe(process.env.UAT_RUNNER_OBJECT_STORAGE_URL);

      // Without the mTLS client identity the same daemon rejects the handshake.
      const emptyDir = path.join(tempRoot, "empty-credentials");
      fs.mkdirSync(emptyDir);
      process.env.CREDENTIALS_DIRECTORY = emptyDir;
      const noCert = await fetchEnvironment(instance, session);
      const failed = noCert.probes.find((probe: any) => probe.id === "object-storage");
      expect(failed.ok).toBe(false);
      expect(failed.status).toBeNull();
      expect(String(failed.detail)).toMatch(/EPROTO|TLS handshake/i);
    } finally {
      instance.stop();
    }
  });
});
