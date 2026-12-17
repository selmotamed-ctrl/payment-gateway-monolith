import { PROVIDER_DOCS } from "virtual:provider-docs";
import type { ProviderDocSummary, ProviderManifest } from "@/types/providerDocs";
import { triggerBlobDownload } from "@/utils/api";

export { PROVIDER_DOCS };
export type { ProviderDocSummary, ProviderManifest };

export const DOC_LABELS: Record<string, string> = {
  README: "Overview",
  authentication: "Authentication",
  endpoints: "Endpoints",
  lifecycle: "Lifecycle & FSM",
  webhooks: "Webhooks",
  errors: "Errors",
  testing: "Testing & chaos",
  reconciliation: "Reconciliation",
  examples: "Examples",
  changelog: "Changelog",
};

export const findProviderDoc = (code: string | null | undefined): ProviderDocSummary | undefined => {
  const needle = String(code ?? "").trim().toLowerCase();
  return PROVIDER_DOCS.find(
    (provider) =>
      provider.code.toLowerCase() === needle ||
      provider.railCode.toLowerCase() === needle ||
      provider.gatewayCode.toLowerCase() === needle ||
      provider.aliases.some((alias) => alias.toLowerCase() === needle),
  );
};

export const providerDocFileUrl = (code: string, file: string): string =>
  `/provider-docs/${encodeURIComponent(code)}/v1/${encodeURIComponent(file)}`;

export const providerManifestUrl = (code: string): string =>
  `/provider-docs/${encodeURIComponent(code)}/manifest.json`;

export const fetchProviderManifest = async (code: string): Promise<ProviderManifest> => {
  const response = await fetch(providerManifestUrl(code), { headers: { accept: "application/json" } });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return (await response.json()) as ProviderManifest;
};

export const fetchProviderDocText = async (code: string, docKey: string): Promise<string> => {
  const file = docKey === "README" ? "README.md" : `${docKey}.md`;
  const response = await fetch(providerDocFileUrl(code, file), { headers: { accept: "text/markdown" } });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response.text();
};

export const fetchProviderDocJson = async (code: string, file: "openapi.json" | "asyncapi.json"): Promise<unknown> => {
  const response = await fetch(providerDocFileUrl(code, file), { headers: { accept: "application/json" } });
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response.json();
};

export const downloadProviderDocFile = async (code: string, file: string, filename?: string): Promise<void> => {
  const url = providerDocFileUrl(code, file);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  const blob = await response.blob();
  triggerBlobDownload(blob, filename ?? `${code}-${file}`);
};

export const providerDisplayName = (provider: ProviderDocSummary, locale: string): string =>
  locale === "ar" && provider.displayName.ar ? provider.displayName.ar : provider.displayName.en;
