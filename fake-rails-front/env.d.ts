/// <reference types="vite/client" />

declare module "*.scss";
declare module "*.css";

declare module "virtual:provider-docs" {
  import type { ProviderDocSummary } from "./src/types/providerDocs";
  export const PROVIDER_DOCS: ProviderDocSummary[];
  export default PROVIDER_DOCS;
}
