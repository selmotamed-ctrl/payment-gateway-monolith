export interface ProviderEndpoint {
  method: string;
  path: string;
  phase: string;
  operation: string;
  authRequired?: boolean;
  generic?: boolean;
}

export interface ProviderDescriptor {
  railCode: string;
  gatewayCode: string;
  name: string;
  collectionModes: string[];
  aliases: string[];
  defaultOtp?: string;
  otpLength?: number;
  providerAuthRequired?: boolean;
  endpoints?: ProviderEndpoint[];
  executionPlane?: string;
  latestSupportedSchema?: number | string;
}

export interface TransactionRow {
  id: string;
  gateway_code: string;
  rail_code: string;
  execution_plane?: string;
  env?: string;
  our_reference: string;
  provider_reference: string;
  network_reference?: string | null;
  idempotency_key?: string | null;
  requested_amount_wire?: string;
  normalized_amount_lyd: string;
  settled_amount_lyd?: string | null;
  gateway_fee_lyd?: string;
  currency: string;
  collection_mode: string;
  customer_identifier_masked?: string | null;
  expected_otp?: string | null;
  merchant_id?: string | null;
  qr_payload?: string | null;
  deep_link_url?: string | null;
  redirect_url?: string | null;
  account_id?: string | null;
  held_amount_lyd?: string | null;
  status: string;
  assigned_fail_phase?: string | null;
  assigned_failure_mode?: string | null;
  inquiry_override_status?: string | null;
  return_url?: string | null;
  cancel_url?: string | null;
  webhook_url?: string | null;
  is_seeded_historical?: number;
  created_at: string;
  updated_at: string;
}

export interface StepEvent {
  id: string;
  transaction_id?: string | null;
  gateway_code: string;
  phase: string;
  method: string;
  path: string;
  request_headers_json: string;
  request_body_raw: string;
  response_status?: number | null;
  response_body_raw?: string | null;
  injected_fault?: string | null;
  duration_ms?: number;
  created_at: string;
}

export interface WebhookDelivery {
  id: string;
  transaction_id: string;
  execution_plane?: string;
  gateway_code: string;
  url: string;
  request_headers_json: string;
  request_body_raw: string;
  signature_valid: number | boolean;
  attempt: number;
  max_attempts: number;
  state: string;
  response_status?: number | null;
  response_body_raw?: string | null;
  scheduled_for: string;
  sent_at?: string | null;
  error?: string | null;
  created_at: string;
}

export interface AccountRow {
  id: string;
  rail_code: string;
  gateway_code: string;
  execution_plane?: string;
  merchant_id?: string | null;
  instrument_type: string;
  identifier: string;
  holder_name: string;
  secret_pin: string;
  expiry?: string | null;
  currency: string;
  available_balance_lyd: string;
  reserved_balance_lyd: string;
  daily_limit_lyd: string;
  daily_spent_lyd: string;
  daily_spent_date?: string | null;
  status: string;
  static_otp?: string | null;
  preset_fault?: string | null;
  notes?: string | null;
  created_at: string;
  updated_at: string;
}

export interface CredentialRow {
  id: string;
  provider: string;
  merchantId?: string | null;
  executionPlane: string;
  label?: string | null;
  keyId: string;
  scheme: string;
  status: string;
  expiresAt?: string | null;
  rotatedFrom?: string | null;
  createdAt: string;
  updatedAt: string;
  revokedAt?: string | null;
}

export interface Scenario {
  railCode: string;
  gatewayCode: string;
  enabled: boolean;
  overallFailureChancePercent: number;
  phaseBreakdown: {
    initiateFailWeight: number;
    submitFailWeight: number;
    verifyFailWeight: number;
    webhookFailWeight: number;
    refundFailWeight: number;
  };
  failureModeWeights: Record<string, number>;
  latencyMs: { min: number; max: number };
  autoApproveAsyncAfterSec: number | null;
  webhookBehavior: {
    delaySeconds: number;
    duplicateCount: number;
    outOfOrderPendingAfterPaid: boolean;
    corruptSignatureChancePercent: number;
  };
  bypassMagicTriggers: boolean;
}

export interface StatementRow {
  id: string;
  gateway_code: string;
  format: string;
  currency?: string;
  execution_plane?: string;
  window_start: string;
  window_end: string;
  anomaly_json: string;
  row_count: number;
  created_at: string;
}

export interface ClearingPool {
  id: string;
  gateway_code: string;
  rail_code: string;
  currency?: string;
  pending_settlement_lyd: string;
  settled_lyd: string;
  accumulated_gateway_fee_lyd: string;
  tx_count: number;
  updated_at: string;
  execution_plane?: string;
}

export interface SummaryResponse {
  totals: Array<{ status: string; count: number; amount: string }>;
  rails: Array<{ rail_code: string; count: number }>;
  pendingActions: TransactionRow[];
  plane?: string;
  at?: string;
}

export interface HealthResponse {
  status?: string;
  service?: string;
  release?: string | null;
  commit?: string | null;
  ok?: boolean;
  storeMode?: string;
  schemaVersion?: number;
  executionPlane?: string;
  ready?: boolean;
}

export interface ReadyResponse {
  status?: string;
  ready: boolean;
  service?: string;
  executionPlane?: string;
  providerAuthRequired?: boolean;
  store?: {
    mode?: string;
    engine?: string;
    schemaVersion?: number;
    latestSchemaVersion?: number;
    supported?: boolean;
    checkedAt?: string;
  };
  storeMode?: string;
  schemaVersion?: number;
  latestSchemaVersion?: number;
  catalog?: {
    engine?: string;
    latestSchemaVersion?: number;
    migrationModel?: string;
    postgresSchemaCommitted?: boolean;
    postgresSchemaBytes?: number;
  };
  loops?: {
    autoApproval?: { enabled?: boolean; ticks?: number; lastRunAtMs?: number };
    holdSweep?: { enabled?: boolean; ticks?: number; lastRunAtMs?: number };
  };
  queues?: {
    webhooksQueued?: number;
    webhooksFailed?: number;
    idempotencyInProgress?: number;
    idempotencyCompleted?: number;
    pendingTransactions?: number;
  };
  metrics?: {
    railRequests?: number;
    socketResets?: number;
    sseClients?: number;
  };
  maintenance?: Record<string, unknown>;
  at?: string;
}
