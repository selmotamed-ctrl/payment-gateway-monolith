// Shared view context type for the v3.2 SPA.
import type { EnvironmentDiagnostics, V3State } from "./api.ts";

export interface ViewContext {
  state: V3State;
  env: EnvironmentDiagnostics | null;
  refreshState: () => Promise<V3State>;
  refreshEnv: () => Promise<void>;
  rerender: () => void;
  navigate: (href: string) => void;
  toast: (message: string) => void;
}
