export interface ProviderDocFile {
  key: string;
  file: string;
  label: string;
}

export interface ProviderDocSummary {
  code: string;
  family: string;
  railCode: string;
  gatewayCode: string;
  gatewayCodes: string[];
  aliases: string[];
  displayName: { en: string; ar: string };
  operator: string;
  country: string;
  kind: string;
  status: string;
  description: string;
  basePath: string;
  providerBasePath: string;
  contractVersion: string;
  schemaVersion: string;
  collectionModes: string[];
  authProfileTypes: string[];
  webhookSigning: {
    algorithm: string;
    canonicalizationMode: string;
    signatureHeader: string;
    timestampHeader: string;
  };
  endpointCount: number;
  operationCount: number;
  features: Record<string, boolean>;
  docs: ProviderDocFile[];
  hasOpenApi: boolean;
  hasAsyncApi: boolean;
}

export interface ProviderManifest {
  schemaVersion: string;
  contractVersion: string;
  provider: {
    code: string;
    family: string;
    gatewayCodes: string[];
    railCode: string;
    aliases: string[];
    displayName: { en: string; ar: string };
    operator: string;
    country: string;
    kind: string;
    status: string;
    description: string;
    basePath: string;
    providerBasePath: string;
    blueprintKeys?: string[];
    blueprintRailCode?: string;
    descriptor?: Record<string, unknown>;
  };
  capabilities: {
    collectionModes: string[];
    collectionModeDetails?: Array<{ mode: string; description?: string; customerAction?: string }>;
    operations?: Record<string, boolean>;
    features?: Record<string, boolean>;
  };
  operations?: Array<{
    id: string;
    name: string;
    phase: string;
    supported: boolean;
    mode?: string;
    endpointIds?: string[];
    description?: string;
  }>;
  auth?: {
    profiles?: Array<{
      id: string;
      type: string;
      apply?: string;
      required?: boolean;
      credentialRef?: string;
      headers?: Array<{ name: string; format?: string; required?: boolean; description?: string }>;
      description?: string;
      rotation?: Record<string, unknown>;
    }>;
    inboundVerification?: Record<string, unknown>;
    rotation?: Record<string, unknown>;
  };
  amount?: Record<string, unknown>;
  lifecycle?: {
    states?: string[];
    initialState?: string;
    terminalStates?: string[];
    transitions?: Array<Record<string, unknown>>;
    wireStatuses?: Record<string, string>;
    statusMappings?: Array<Record<string, unknown>>;
    holds?: Record<string, unknown>;
    refunds?: Record<string, unknown>;
  };
  endpoints?: Array<{
    id: string;
    operation: string;
    phase: string;
    method: string;
    path: string;
    summary?: string;
    description?: string;
    contentTypes?: string[];
    auth?: string;
    idempotency?: string;
    request?: Record<string, unknown>;
    response?: Record<string, unknown>;
    errorMap?: Record<string, string>;
    statusMap?: Record<string, string>;
  }>;
  webhooks?: {
    envelope?: Record<string, unknown>;
    signing?: {
      profileId?: string;
      algorithm?: string;
      canonicalizationMode?: string;
      outputEncoding?: string;
      signatureHeader?: string;
      timestampHeader?: string | null;
      timestampToleranceSeconds?: number;
      canonicalString?: string;
      verificationSteps?: string[];
    };
    correlation?: Record<string, unknown>;
    events?: Array<{ name?: string; type?: string; description?: string }>;
    retry?: Record<string, unknown>;
    channels?: Record<string, unknown>;
  };
  testing?: {
    accounts?: Array<Record<string, unknown>>;
    magicInputs?: Array<Record<string, unknown>>;
    scenarios?: Array<Record<string, unknown>>;
    chaosModes?: Array<Record<string, unknown>>;
    [key: string]: unknown;
  };
  reconciliation?: Record<string, unknown>;
  errors?: Record<string, unknown>;
  examples?: Record<string, unknown>;
  hosted?: Record<string, unknown>;
  changelog?: Array<Record<string, unknown>>;
}
