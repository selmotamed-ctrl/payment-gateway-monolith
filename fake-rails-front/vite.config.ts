import { fileURLToPath, URL } from "node:url";
import fs from "node:fs";
import path from "node:path";
import { defineConfig, loadEnv, type Plugin } from "vite";
import vueJsx from "vue-jsx/vite";
import type { ProviderDocSummary, ProviderManifest } from "./src/types/providerDocs";

const DOC_FILES = [
  { key: "README", file: "README.md", label: "Overview" },
  { key: "authentication", file: "authentication.md", label: "Authentication" },
  { key: "endpoints", file: "endpoints.md", label: "Endpoints" },
  { key: "lifecycle", file: "lifecycle.md", label: "Lifecycle & FSM" },
  { key: "webhooks", file: "webhooks.md", label: "Webhooks" },
  { key: "errors", file: "errors.md", label: "Errors" },
  { key: "testing", file: "testing.md", label: "Testing & chaos" },
  { key: "reconciliation", file: "reconciliation.md", label: "Reconciliation" },
  { key: "examples", file: "examples.md", label: "Examples" },
  { key: "changelog", file: "changelog.md", label: "Changelog" },
];

const CONTENT_TYPES: Record<string, string> = {
  ".md": "text/markdown; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".txt": "text/plain; charset=utf-8",
  ".yaml": "application/yaml; charset=utf-8",
  ".yml": "application/yaml; charset=utf-8",
};

const safeChild = (root: string, relative: string): string | null => {
  const normalized = path.posix.normalize(relative.replace(/\\/g, "/")).replace(/^\/+/, "");
  if (!normalized || normalized.startsWith("..") || normalized.includes("\0")) return null;
  const resolved = path.resolve(root, normalized);
  const rootResolved = path.resolve(root);
  if (resolved !== rootResolved && !resolved.startsWith(rootResolved + path.sep)) return null;
  return resolved;
};

const walkFiles = (dir: string, base = dir, out: string[] = []): string[] => {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walkFiles(full, base, out);
    else out.push(path.relative(base, full).replace(/\\/g, "/"));
  }
  return out;
};

/** Serves generated provider contracts from `docs/providers` and `provider-contracts`. */
const providerDocsPlugin = (docsRoot: string, contractsRoot: string): Plugin => {
  const virtualId = "virtual:provider-docs";
  const resolvedId = `\0${virtualId}`;
  const buildSummaries = (): ProviderDocSummary[] => {
    if (!fs.existsSync(contractsRoot)) return [];
    const codes = fs
      .readdirSync(contractsRoot, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map((entry) => entry.name)
      .filter((code) => fs.existsSync(path.join(contractsRoot, code, "v1", "manifest.json")))
      .sort();
    return codes.map((code) => {
      const manifestPath = path.join(contractsRoot, code, "v1", "manifest.json");
      const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8")) as ProviderManifest;
      const docsDir = path.join(docsRoot, code, "v1");
      const docs = DOC_FILES.filter((doc) => fs.existsSync(path.join(docsDir, doc.file)));
      return {
        code: manifest.provider.code || code,
        family: manifest.provider.family || code,
        railCode: manifest.provider.railCode || manifest.provider.gatewayCodes?.[0] || code,
        gatewayCode: manifest.provider.gatewayCodes?.[0] || code,
        gatewayCodes: manifest.provider.gatewayCodes ?? [code],
        aliases: manifest.provider.aliases ?? [],
        displayName: {
          en: manifest.provider.displayName?.en || manifest.provider.descriptor?.name || code,
          ar: manifest.provider.displayName?.ar || manifest.provider.displayName?.en || code,
        },
        operator: manifest.provider.operator ?? "",
        country: manifest.provider.country ?? "",
        kind: manifest.provider.kind ?? "",
        status: manifest.provider.status ?? "",
        description: manifest.provider.description ?? "",
        basePath: manifest.provider.basePath ?? `/rails/${code}`,
        providerBasePath: manifest.provider.providerBasePath ?? `/providers/${code}/v1`,
        contractVersion: manifest.contractVersion ?? "v1",
        schemaVersion: manifest.schemaVersion ?? "1.0",
        collectionModes: manifest.capabilities?.collectionModes ?? [],
        authProfileTypes: [...new Set((manifest.auth?.profiles ?? []).map((profile) => profile.type).filter(Boolean))],
        webhookSigning: {
          algorithm: manifest.webhooks?.signing?.algorithm ?? "",
          canonicalizationMode: manifest.webhooks?.signing?.canonicalizationMode ?? "",
          signatureHeader: manifest.webhooks?.signing?.signatureHeader ?? "",
          timestampHeader: manifest.webhooks?.signing?.timestampHeader ?? "",
        },
        endpointCount: manifest.endpoints?.length ?? 0,
        operationCount: manifest.operations?.length ?? 0,
        features: manifest.capabilities?.features ?? {},
        docs,
        hasOpenApi: fs.existsSync(path.join(docsDir, "openapi.json")),
        hasAsyncApi: fs.existsSync(path.join(docsDir, "asyncapi.json")),
      } satisfies ProviderDocSummary;
    });
  };

  const resolveProviderDocRequest = (rawPath: string): { filePath: string; contentType: string } | "index" | null => {
    let pathname = rawPath.split("?")[0] ?? "";
    try {
      pathname = decodeURIComponent(pathname);
    } catch {
      return null;
    }
    if (pathname === "/provider-docs/index.json") return "index";
    if (!pathname.startsWith("/provider-docs/")) return null;
    const relative = pathname.slice("/provider-docs/".length);
    if (relative === "INDEX.md") {
      const filePath = safeChild(docsRoot, "INDEX.md");
      return filePath ? { filePath, contentType: CONTENT_TYPES[".md"]! } : null;
    }
    const manifestMatch = /^([a-z0-9_]+)\/manifest\.json$/i.exec(relative);
    if (manifestMatch) {
      const filePath = safeChild(contractsRoot, `${manifestMatch[1]}/v1/manifest.json`);
      return filePath && fs.existsSync(filePath)
        ? { filePath, contentType: CONTENT_TYPES[".json"]! }
        : null;
    }
    const filePath = safeChild(docsRoot, relative);
    if (!filePath || !fs.statSync(filePath, { throwIfNoEntry: false })?.isFile()) return null;
    const ext = path.extname(filePath).toLowerCase();
    return { filePath, contentType: CONTENT_TYPES[ext] ?? "application/octet-stream" };
  };

  const middleware = (req: any, res: any, next: any) => {
    const url = String(req.url ?? "");
    if (!url.startsWith("/provider-docs/")) {
      next();
      return;
    }
    const resolved = resolveProviderDocRequest(url);
    if (!resolved) {
      res.statusCode = 404;
      res.setHeader("content-type", "text/plain; charset=utf-8");
      res.end("Not found");
      return;
    }
    if (resolved === "index") {
      res.statusCode = 200;
      res.setHeader("content-type", CONTENT_TYPES[".json"]!);
      res.end(JSON.stringify(buildSummaries()));
      return;
    }
    try {
      const content = fs.readFileSync(resolved.filePath);
      res.statusCode = 200;
      res.setHeader("content-type", resolved.contentType);
      res.setHeader("cache-control", "no-cache");
      res.end(content);
    } catch {
      res.statusCode = 404;
      res.end("Not found");
    }
  };

  return {
    name: "fake-rails-provider-docs",
    resolveId(id) {
      if (id === virtualId) return resolvedId;
      return null;
    },
    load(id) {
      if (id === resolvedId) {
        const summaries = buildSummaries();
        return `export const PROVIDER_DOCS = ${JSON.stringify(summaries)};\nexport default PROVIDER_DOCS;`;
      }
      return null;
    },
    configureServer(server) {
      server.middlewares.use(middleware);
    },
    configurePreviewServer(server) {
      server.middlewares.use(middleware);
    },
    generateBundle() {
      if (!fs.existsSync(docsRoot)) return;
      for (const relative of walkFiles(docsRoot)) {
        const filePath = path.join(docsRoot, relative);
        this.emitFile({
          type: "asset",
          fileName: `provider-docs/${relative}`,
          source: fs.readFileSync(filePath),
        });
      }
      if (fs.existsSync(contractsRoot)) {
        for (const entry of fs.readdirSync(contractsRoot, { withFileTypes: true })) {
          if (!entry.isDirectory()) continue;
          const manifestPath = path.join(contractsRoot, entry.name, "v1", "manifest.json");
          if (!fs.existsSync(manifestPath)) continue;
          this.emitFile({
            type: "asset",
            fileName: `provider-docs/${entry.name}/manifest.json`,
            source: fs.readFileSync(manifestPath),
          });
        }
      }
      this.emitFile({
        type: "asset",
        fileName: "provider-docs/index.json",
        source: JSON.stringify(buildSummaries(), null, 2),
      });
    },
  };
};

export default ({ mode }: { mode: string }) => {
  const loaded = loadEnv(mode, process.cwd());
  const backend = loaded.VITE_FAKE_RAILS_API || "http://127.0.0.1:4104";
  const docsRoot = fileURLToPath(new URL("../docs/providers", import.meta.url));
  const contractsRoot = fileURLToPath(new URL("../provider-contracts", import.meta.url));
  return defineConfig({
    plugins: [
      vueJsx({ vapor: true }),
      providerDocsPlugin(docsRoot, contractsRoot),
    ],
    build: {
      assetsInlineLimit: 0,
      reportCompressedSize: mode !== "fast",
      sourcemap: false,
    },
    resolve: {
      dedupe: ["vue", "@vue/runtime-vapor", "@vue/runtime-dom", "vue-router", "vue-i18n"],
      alias: {
        "@": fileURLToPath(new URL("./src", import.meta.url)),
        "vue-i18n": fileURLToPath(new URL("./node_modules/vue-i18n/dist/vue-i18n.mjs", import.meta.url)),
        "@pg/ui": fileURLToPath(new URL("../packages/ui/src", import.meta.url)),
      },
    },
    server: {
      port: 5104,
      // Same convention as the other portals: one extra hostname (LAN/Tailscale/Codespaces forwarded host).
      ...(loaded.VITE_MY_TAILSCALE ? { allowedHosts: [loaded.VITE_MY_TAILSCALE] } : {}),
      proxy: {
        "/portal-api": { target: backend, changeOrigin: true },
        "/rails": { target: backend, changeOrigin: true },
        "/sdk": { target: backend, changeOrigin: true },
        "/health": { target: backend, changeOrigin: true },
      },
    },
    css: {
      preprocessorOptions: {
        sass: { api: "modern-compiler" },
        scss: { api: "modern-compiler" },
      },
    },
  });
};
