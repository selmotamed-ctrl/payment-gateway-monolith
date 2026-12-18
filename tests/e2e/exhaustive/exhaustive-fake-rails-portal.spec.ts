import { expect, test, type Page, type Route } from "@playwright/test";

const PROVIDERS = [
  {
    railCode: "edfali",
    gatewayCode: "edfali",
    name: "Edfali",
    collectionModes: ["OTP_PULL"],
    aliases: ["edfali"],
    defaultOtp: "1234",
    otpLength: 4,
    providerAuthRequired: false,
    endpoints: [{ method: "POST", path: "/verify", phase: "INITIATE", operation: "initiate" }],
  },
  {
    railCode: "ly_pay",
    gatewayCode: "cbl_lypay",
    name: "CBL LYPay",
    collectionModes: ["QR_DISPLAY", "PUSH_APPROVAL"],
    aliases: ["ly_pay", "cbl_lypay"],
    defaultOtp: "123456",
    otpLength: 6,
    providerAuthRequired: false,
    endpoints: [{ method: "POST", path: "/qr", phase: "INITIATE", operation: "initiate" }],
  },
  {
    railCode: "evopay",
    gatewayCode: "evo_pay",
    name: "Evo Pay",
    collectionModes: ["QR_DISPLAY", "PUSH_APPROVAL"],
    aliases: ["evopay", "evo_pay"],
    defaultOtp: "123456",
    otpLength: 6,
    providerAuthRequired: false,
    endpoints: [{ method: "POST", path: "/initiate", phase: "INITIATE", operation: "initiate" }],
  },
  {
    railCode: "sadad",
    gatewayCode: "sadad",
    name: "Sadad",
    collectionModes: ["OTP_PULL"],
    aliases: ["sadad"],
    defaultOtp: "123456",
    otpLength: 6,
    providerAuthRequired: false,
    endpoints: [{ method: "POST", path: "/verify", phase: "INITIATE", operation: "initiate" }],
  },
];

const TX_ONE = {
  id: "11111111-1111-4111-8111-111111111111",
  gateway_code: "edfali",
  rail_code: "edfali",
  execution_plane: "SANDBOX",
  env: "SANDBOX",
  our_reference: "PAY-TEST-0001",
  provider_reference: "PRV-TEST-0001",
  network_reference: null,
  idempotency_key: "idem-1",
  requested_amount_wire: "25.00",
  normalized_amount_lyd: "25.0000",
  settled_amount_lyd: null,
  gateway_fee_lyd: "0.2500",
  currency: "LYD",
  collection_mode: "OTP_PULL",
  customer_identifier_masked: "091****001",
  expected_otp: "1234",
  merchant_id: "22222222-2222-4222-8222-222222222222",
  qr_payload: null,
  deep_link_url: null,
  redirect_url: null,
  account_id: "acc-1",
  held_amount_lyd: "25.0000",
  status: "AWAITING_ACTION",
  assigned_fail_phase: null,
  assigned_failure_mode: null,
  inquiry_override_status: null,
  return_url: "https://shop.example/return",
  cancel_url: "https://shop.example/cancel",
  webhook_url: "https://core.example/api/v1/inbound/edfali/sandbox/edfali-webhook",
  is_seeded_historical: 0,
  created_at: "2026-12-17T09:00:00.000Z",
  updated_at: "2026-12-17T09:01:00.000Z",
};

const TX_TWO = {
  ...TX_ONE,
  id: "33333333-3333-4333-8333-333333333333",
  gateway_code: "cbl_lypay",
  rail_code: "ly_pay",
  our_reference: "PAY-TEST-0002",
  provider_reference: "PRV-TEST-0002",
  collection_mode: "QR_DISPLAY",
  status: "PAID",
  settled_amount_lyd: "50.0000",
  normalized_amount_lyd: "50.0000",
  amount: "50.0000",
};

const DELIVERY = {
  id: "deliv-1",
  transaction_id: TX_ONE.id,
  execution_plane: "SANDBOX",
  gateway_code: "edfali",
  url: "https://core.example/api/v1/inbound/edfali/sandbox/edfali-webhook",
  request_headers_json: '{"x-signature":"abc123","content-type":"application/json"}',
  request_body_raw: '{"reference":"PAY-TEST-0001","status":"PAID"}',
  signature_valid: 1,
  attempt: 1,
  max_attempts: 3,
  state: "SENT",
  response_status: 200,
  response_body_raw: '{"ok":true}',
  scheduled_for: "2026-12-17T09:02:00.000Z",
  sent_at: "2026-12-17T09:02:01.000Z",
  error: null,
  created_at: "2026-12-17T09:02:00.000Z",
};

const ACCOUNTS = [
  {
    id: "acc-1",
    rail_code: "edfali",
    gateway_code: "edfali",
    execution_plane: "SANDBOX",
    merchant_id: null,
    instrument_type: "MOBILE_WALLET",
    identifier: "0910000001",
    holder_name: "Edfali — High-Balance Test Account",
    secret_pin: "1234",
    expiry: "12/28",
    currency: "LYD",
    available_balance_lyd: "50000.0000",
    reserved_balance_lyd: "0.0000",
    daily_limit_lyd: "25000.0000",
    daily_spent_lyd: "0.0000",
    daily_spent_date: null,
    status: "ACTIVE",
    static_otp: null,
    preset_fault: null,
    notes: "Default rich test account",
    created_at: "2026-12-17T08:00:00.000Z",
    updated_at: "2026-12-17T08:00:00.000Z",
  },
  {
    id: "acc-2",
    rail_code: "ly_pay",
    gateway_code: "cbl_lypay",
    execution_plane: "SANDBOX",
    merchant_id: "22222222-2222-4222-8222-222222222222",
    instrument_type: "MOBILE_WALLET",
    identifier: "0910000002",
    holder_name: "Merchant Copy Account",
    secret_pin: "1234",
    expiry: "12/28",
    currency: "LYD",
    available_balance_lyd: "1500.0000",
    reserved_balance_lyd: "0.0000",
    daily_limit_lyd: "2000.0000",
    daily_spent_lyd: "0.0000",
    daily_spent_date: null,
    status: "ACTIVE",
    static_otp: "123456",
    preset_fault: null,
    notes: null,
    created_at: "2026-12-17T08:05:00.000Z",
    updated_at: "2026-12-17T08:05:00.000Z",
  },
];

const CREDENTIALS = [
  {
    id: "cred-1",
    provider: "edfali",
    merchantId: null,
    executionPlane: "SANDBOX",
    label: "Default test key",
    keyId: "frk_testkey1",
    scheme: "API_KEY",
    status: "ACTIVE",
    expiresAt: null,
    rotatedFrom: null,
    createdAt: "2026-12-17T08:00:00.000Z",
    updatedAt: "2026-12-17T08:00:00.000Z",
    revokedAt: null,
  },
  {
    id: "cred-2",
    provider: "cbl_lypay",
    merchantId: "22222222-2222-4222-8222-222222222222",
    executionPlane: "SANDBOX",
    label: "Merchant key",
    keyId: "frk_testkey2",
    scheme: "BEARER",
    status: "REVOKED",
    expiresAt: "2027-01-01T00:00:00.000Z",
    rotatedFrom: null,
    createdAt: "2026-12-16T08:00:00.000Z",
    updatedAt: "2026-12-16T08:00:00.000Z",
    revokedAt: "2026-12-16T09:00:00.000Z",
  },
];

const RAILS = PROVIDERS.map((provider) => ({
  railCode: provider.railCode,
  gatewayCode: provider.gatewayCode,
  name: provider.name,
  collectionModes: provider.collectionModes,
  aliases: provider.aliases,
  defaultOtp: provider.defaultOtp,
  otpLength: provider.otpLength,
}));

const makeScenario = (railCode: string, gatewayCode: string) => ({
  railCode,
  gatewayCode,
  enabled: true,
  overallFailureChancePercent: 0,
  phaseBreakdown: {
    initiateFailWeight: 20,
    submitFailWeight: 40,
    verifyFailWeight: 15,
    webhookFailWeight: 15,
    refundFailWeight: 10,
  },
  failureModeWeights: {
    TERMINAL_DECLINE_INSUFFICIENT_FUNDS: 18,
    LIMIT_EXCEEDED_CUSTOMER_CEILING: 8,
    WRONG_OTP_RETRYABLE: 12,
    HTTP_500_GATEWAY_FAULT: 14,
    TIMEOUT_HANG_ABOVE_STEP_TTL: 14,
    SOCKET_RESET_MID_STREAM: 8,
    MALFORMED_OR_UNMAPPED_200_BODY: 8,
    RATE_LIMIT_HTTP_429: 6,
    AMOUNT_ROUNDING_MISMATCH: 6,
    CONFLICTING_WEBHOOK_VS_INQUIRY: 6,
  },
  latencyMs: { min: 40, max: 250 },
  autoApproveAsyncAfterSec: null,
  webhookBehavior: {
    delaySeconds: 0,
    duplicateCount: 1,
    outOfOrderPendingAfterPaid: false,
    corruptSignatureChancePercent: 0,
  },
  bypassMagicTriggers: false,
});

const STATEMENTS = [
  {
    id: "stmt-1",
    gateway_code: "cbl_lypay",
    format: "csv",
    currency: "LYD",
    execution_plane: "SANDBOX",
    window_start: "2026-11-17T00:00:00.000Z",
    window_end: "2026-12-17T23:59:59.999Z",
    anomaly_json: '{"feeVariancePercent":25,"feeVarianceAmount":0.15,"omitOne":false,"addUnrecorded":false}',
    row_count: 4,
    created_at: "2026-12-17T08:10:00.000Z",
  },
];

const POOLS = [
  {
    id: "pool-1",
    gateway_code: "cbl_lypay",
    rail_code: "ly_pay",
    currency: "LYD",
    pending_settlement_lyd: "120.0000",
    settled_lyd: "80.0000",
    accumulated_gateway_fee_lyd: "2.5000",
    tx_count: 8,
    updated_at: "2026-12-17T09:00:00.000Z",
    execution_plane: "SANDBOX",
  },
];

interface CapturedCall {
  method: string;
  path: string;
  search: string;
  body: unknown;
}

const seedSession = async (page: Page, locale: "en" | "ar" = "en"): Promise<void> => {
  await page.addInitScript(
    ([localeCode]) => {
      window.localStorage.setItem("locale-name", localeCode);
      window.localStorage.setItem("fake-rails-csrf", "test-csrf");
      window.localStorage.setItem(
        "fake-rails-user",
        JSON.stringify({ username: "tester_admin", environment: "SANDBOX", allowInProduction: false }),
      );
    },
    [locale] as const,
  );
};

const installMocks = async (
  page: Page,
  calls: CapturedCall[],
  options: {
    readyStatus?: number;
    readyPayload?: Record<string, unknown>;
    sendNowDelivery?: Record<string, unknown>;
  } = {},
): Promise<void> => {
  let scenarios = Object.fromEntries(RAILS.map((rail) => [rail.railCode, makeScenario(rail.railCode, rail.gatewayCode)]));
  const auditByRail: Record<string, Array<Record<string, unknown>>> = {};
  const pushAudit = (rail: string, action: string, payload: Record<string, unknown>) => {
    const rows = auditByRail[rail] ?? (auditByRail[rail] = []);
    rows.unshift({
      id: `audit-${rows.length + 1}`,
      execution_plane: "SANDBOX",
      actor: "tester_admin",
      action,
      target: rail,
      payload_json: JSON.stringify(payload),
      created_at: new Date(Date.UTC(2026, 11, 17, 9, 10, rows.length)).toISOString(),
    });
  };
  const json = (route: Route, body: unknown, status = 200) =>
    route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });

  const defaultReady = {
    status: "ready",
    ready: true,
    service: "fake-rails-back",
    executionPlane: "SANDBOX",
    providerAuthRequired: false,
    store: {
      mode: "sqlite",
      engine: "sqlite",
      schemaVersion: 7,
      latestSchemaVersion: 7,
      supported: true,
      checkedAt: "2026-12-17T09:00:00.000Z",
    },
    storeMode: "sqlite",
    schemaVersion: 7,
    latestSchemaVersion: 7,
    catalog: {
      engine: "sqlite",
      latestSchemaVersion: 7,
      migrationModel: "versioned-forward-only",
      postgresSchemaCommitted: true,
      postgresSchemaBytes: 1234,
    },
    loops: {
      autoApproval: { enabled: true, ticks: 42, lastRunAtMs: 1797507600000 },
      holdSweep: { enabled: true, ticks: 17, lastRunAtMs: 1797507600000 },
    },
    queues: {
      webhooksQueued: 1,
      webhooksFailed: 0,
      idempotencyInProgress: 0,
      idempotencyCompleted: 3,
      pendingTransactions: 1,
    },
    metrics: { railRequests: 5, socketResets: 0, sseClients: 1 },
    maintenance: { idempotencyPurge: "opportunistic" },
    at: "2026-12-17T09:00:00.000Z",
  };

  await page.route("**/ready", (route) =>
    json(route, options.readyPayload ?? defaultReady, options.readyStatus ?? 200),
  );

  await page.route("**/portal-api/**", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const path = url.pathname.replace(/^\/portal-api/, "");
    const method = request.method();
    let body: unknown = undefined;
    const raw = request.postData();
    if (raw) {
      try {
        body = JSON.parse(raw);
      } catch {
        body = raw;
      }
    }
    calls.push({ method, path, search: url.search, body });

    // Auth
    if (path === "/auth/login" && method === "POST") {
      const credentials = body as { username?: string; password?: string };
      if (credentials?.password !== "secret") {
        return json(route, { code: "INVALID_CREDENTIALS", message: "Invalid username or password" }, 401);
      }
      return json(route, {
        csrfToken: "test-csrf",
        user: { username: credentials.username ?? "tester_admin", environment: "SANDBOX", allowInProduction: false },
      });
    }
    if (path === "/auth/me") {
      return json(route, {
        user: { username: "tester_admin", role: "FAKE_RAILS_TESTER", environment: "SANDBOX" },
        csrfToken: "test-csrf",
      });
    }

    // Providers
    if (path === "/providers" && method === "GET") {
      return json(route, { providers: PROVIDERS, plane: "SANDBOX", storeMode: "sqlite" });
    }
    if (/^\/providers\/[^/]+\/docs$/.test(path) && method === "GET") {
      return route.fulfill({
        status: 200,
        contentType: "text/markdown; charset=utf-8",
        body: "# Runtime Edfali contract\n\n- `POST /providers/edfali/v1/verify` — initiate\n- `GET /providers/edfali/v1/credential/check` — credential_check (generic lifecycle operation)\n",
      });
    }
    if (/^\/providers\/[^/]+\/openapi\.json$/.test(path) && method === "GET") {
      return json(route, {
        openapi: "3.1.0",
        info: { title: "Fake Rails — Edfali", version: "v1" },
        paths: { "/providers/edfali/v1/verify": { post: { operationId: "initiate" } } },
      });
    }
    if (/^\/providers\/[^/]+\/asyncapi\.json$/.test(path) && method === "GET") {
      return json(route, {
        asyncapi: "3.0.0",
        info: { title: "Fake Rails — Edfali webhooks", version: "v1" },
        channels: { "payment.paid": { address: "payment.paid" } },
      });
    }
    if (path.startsWith("/providers/") && method === "GET" && !/^\/providers\/[^/]+\/(docs|openapi\.json|asyncapi\.json)$/.test(path)) {
      const code = decodeURIComponent(path.split("/")[2] ?? "");
      const provider = PROVIDERS.find((item) => item.gatewayCode === code || item.railCode === code);
      if (!provider) return json(route, { code: "UNKNOWN_PROVIDER", message: "Unknown provider" }, 404);
      return json(route, { provider: { ...provider, executionPlane: "SANDBOX", latestSupportedSchema: 6 } });
    }

    // Transactions
    if (path === "/transactions/summary") {
      return json(route, {
        totals: [
          { status: "PAID", count: 2, amount: 75 },
          { status: "AWAITING_ACTION", count: 1, amount: 25 },
          { status: "FAILED", count: 1, amount: 5 },
        ],
        rails: [
          { rail_code: "edfali", count: 2 },
          { rail_code: "ly_pay", count: 2 },
        ],
        pendingActions: [TX_ONE],
        plane: "SANDBOX",
        at: "2026-12-17T09:00:00.000Z",
      });
    }
    if (path === "/transactions/stream-ticket" && method === "POST") {
      return json(route, { ticket: "ticket-1", expiresInSeconds: 30 });
    }
    if (path === "/transactions/stream") {
      return route.fulfill({
        status: 200,
        contentType: "text/event-stream",
        body: "event: ready\ndata: {}\n\n",
      });
    }
    if (/^\/transactions\/[^/]+\/action$/.test(path) && method === "POST") {
      return json(route, { ok: true, transaction: TX_ONE });
    }
    if (path === "/transactions" && method === "GET") {
      return json(route, { total: 2, rows: [TX_ONE, TX_TWO], plane: "SANDBOX" });
    }
    if (/^\/transactions\/[^/]+$/.test(path) && method === "GET") {
      const row = path.includes(TX_TWO.id) ? TX_TWO : TX_ONE;
      return json(route, {
        transaction: row,
        events: [
          {
            id: "event-1",
            transaction_id: row.id,
            gateway_code: row.gateway_code,
            phase: "INITIATE",
            method: "POST",
            path: "/verify",
            request_headers_json: '{"authorization":"[redacted]","content-type":"application/json"}',
            request_body_raw: '{"amount":"25.00","customer_phone":"[redacted]"}',
            response_status: 200,
            response_body_raw: '{"status":"AWAITING_CUSTOMER","otp":"[redacted]"}',
            injected_fault: null,
            duration_ms: 42,
            created_at: row.created_at,
          },
        ],
        deliveries: [DELIVERY],
      });
    }

    // Hosted session / helper
    if (/^\/hosted\/session\/[^/]+$/.test(path) && method === "GET") {
      return json(route, {
        transaction: TX_ONE,
        rail: { name: "Edfali", collectionModes: ["OTP_PULL"] },
        action_token: "hosted-action-token",
      });
    }
    if (/^\/hosted\/session\/[^/]+\/action$/.test(path) && method === "POST") {
      return json(route, { ok: true, redirect_url: "https://shop.example/return", transaction: TX_ONE });
    }
    if (/^\/checkout-helper\/[^/]+$/.test(path) && method === "GET") {
      return json(route, {
        activeAttemptSecrets: {
          ourReference: TX_ONE.our_reference,
          providerReference: TX_ONE.provider_reference,
          expectedOtp: "1234",
          collectionMode: "OTP_PULL",
          boundAccountIdentifier: "0910000001",
          boundAccountBalanceAfterHoldLyd: "49975.0000",
          heldAmountLyd: "25.0000",
          canSimulateMobilePushOrQrApproval: false,
          qrPayload: null,
          deepLinkUrl: null,
          redirectUrl: null,
          expiresAt: "2026-12-17T09:30:00.000Z",
          recentWireEvents: [{ phase: "INITIATE", status: 200, durationMs: 42 }],
        },
      });
    }
    if (/^\/checkout-helper\/[^/]+\/simulate-action$/.test(path) && method === "POST") {
      return json(route, { ok: true });
    }

    // Webhooks
    if (path === "/webhooks" && method === "GET") {
      const txFilter = url.searchParams.get("transactionId");
      const deliveries = txFilter && txFilter !== TX_ONE.id ? [] : [DELIVERY];
      return json(route, { deliveries });
    }
    if (/^\/webhooks\/[^/]+\/send-now$/.test(path) && method === "POST") {
      return json(route, { delivery: options.sendNowDelivery ?? { ...DELIVERY, id: path.split("/")[2], state: "SENT" } });
    }
    if (/^\/webhooks\/[^/]+\/(replay|fire|dispute)$/.test(path) && method === "POST") {
      return json(route, { ok: true, delivery: DELIVERY, deliveries: [DELIVERY] }, path.endsWith("/fire") || path.endsWith("/dispute") ? 202 : 200);
    }

    // Accounts + clearing
    if (path === "/accounts" && method === "GET") {
      if (url.searchParams.get("pageSize") === "1") {
        return json(route, { accounts: [ACCOUNTS[0]], total: 2, page: 1, pageSize: 1 });
      }
      const merchant = url.searchParams.get("merchantId");
      const filtered = merchant ? ACCOUNTS.filter((account) => account.merchant_id === merchant) : ACCOUNTS;
      return json(route, { accounts: filtered, total: filtered.length, page: Number(url.searchParams.get("page") ?? 1), pageSize: 25 });
    }
    if (path === "/accounts" && method === "POST") {
      return json(route, { account: { ...ACCOUNTS[0], id: "acc-new", identifier: (body as any)?.identifier ?? "0910000999" } }, 201);
    }
    if (path === "/accounts/reset" && method === "POST") {
      return json(route, { ok: true, removed: 1 });
    }
    if (/^\/accounts\/[^/]+\/restore$/.test(path) && method === "POST") {
      return json(route, { account: ACCOUNTS[0] });
    }
    if (/^\/accounts\/[^/]+\/movements$/.test(path)) {
      return json(route, {
        movements: [
          {
            id: "mov-1",
            account_id: "acc-1",
            transaction_id: TX_ONE.id,
            direction: "DEBIT",
            amount_lyd: "25.0000",
            available_before_lyd: "50000.0000",
            available_after_lyd: "49975.0000",
            reason: "Hold for payment",
            actor: "system",
            created_at: "2026-12-17T09:00:00.000Z",
          },
        ],
      });
    }
    if (/^\/accounts\/[^/]+\/holds$/.test(path)) {
      return json(route, {
        holds: [
          {
            id: "hold-1",
            account_id: "acc-1",
            transaction_id: TX_ONE.id,
            amount_lyd: "25.0000",
            state: "HELD",
            expires_at: "2026-12-17T09:30:00.000Z",
            created_at: "2026-12-17T09:00:00.000Z",
          },
        ],
      });
    }
    if (/^\/accounts\/[^/]+$/.test(path) && method === "GET") {
      return json(route, { account: path.includes("acc-2") ? ACCOUNTS[1] : ACCOUNTS[0] });
    }
    if (/^\/accounts\/[^/]+$/.test(path) && method === "PATCH") {
      return json(route, { account: { ...ACCOUNTS[0], ...(body as object) } });
    }
    if (path === "/clearing/pools") {
      return json(route, { pools: POOLS });
    }
    if (path === "/clearing/generate-statement" && method === "POST") {
      return json(route, {
        rows: [
          {
            id: "entry-1",
            transactionId: TX_ONE.id,
            gatewayCode: "cbl_lypay",
            railCode: "ly_pay",
            accountId: "acc-2",
            ourReference: "PAY-TEST-0002",
            providerReference: "PRV-TEST-0002",
            currency: "LYD",
            status: "PAID",
            entryType: "CAPTURE",
            amountLyd: "50.0000",
            gatewayFeeLyd: "0.5000",
            createdAt: "2026-12-17T09:05:00.000Z",
          },
        ],
        totals: { grossLyd: "50.0000", refundsLyd: "0.0000", netLyd: "50.0000", feesLyd: "0.5000" },
        csv: "our_reference,provider_reference,gateway_code\nPAY-TEST-0002,PRV-TEST-0002,cbl_lypay\n",
      });
    }
    if (path === "/clearing/mark-included" && method === "POST") {
      return json(route, { ok: true, updated: 1 });
    }
    if (path === "/clearing/settle" && method === "POST") {
      return json(route, { ok: true, settled: 1, scope: body });
    }

    // Credentials
    if (path === "/credentials" && method === "GET") {
      return json(route, { credentials: CREDENTIALS, plane: "SANDBOX" });
    }
    if (path === "/credentials" && method === "POST") {
      const provider = (body as any)?.provider ?? "edfali";
      return json(
        route,
        {
          credential: {
            ...CREDENTIALS[0],
            id: "cred-new",
            provider,
            keyId: "frk_new",
            scheme: (body as any)?.scheme ?? "API_KEY",
            label: (body as any)?.label ?? null,
            merchantId: (body as any)?.merchantId ?? null,
          },
          apiKey: "frk_new",
          apiSecret: "frs_secret_once",
          token: "frk_new.frs_secret_once",
        },
        201,
      );
    }
    if (/^\/credentials\/[^/]+\/rotate$/.test(path) && method === "POST") {
      return json(route, {
        credential: { ...CREDENTIALS[0], id: "cred-rotated", keyId: "frk_rotated" },
        apiKey: "frk_rotated",
        apiSecret: "frs_rotated_secret",
        token: "frk_rotated.frs_rotated_secret",
      });
    }
    if (/^\/credentials\/[^/]+\/revoke$/.test(path) && method === "POST") {
      return json(route, { credential: { ...CREDENTIALS[0], status: "REVOKED" } });
    }

    // Scenarios (real audit rows are written by the mock on every mutation)
    if (path === "/scenarios" && method === "GET") {
      return json(route, { rails: RAILS, scenarios: Object.values(scenarios) });
    }
    if (path === "/scenarios/reset" && method === "POST") {
      scenarios = Object.fromEntries(RAILS.map((rail) => [rail.railCode, makeScenario(rail.railCode, rail.gatewayCode)]));
      for (const rail of RAILS) pushAudit(rail.railCode, "SCENARIO_RESET", { source: "reset_all" });
      return json(route, { scenarios: Object.values(scenarios) });
    }
    if (/^\/scenarios\/global\/[^/]+$/.test(path) && method === "POST") {
      const preset = decodeURIComponent(path.split("/").pop() ?? "");
      for (const rail of RAILS) {
        scenarios[rail.railCode] = {
          ...makeScenario(rail.railCode, rail.gatewayCode),
          overallFailureChancePercent: preset === "flaky" ? 25 : 0,
          enabled: preset !== "outage",
        };
        pushAudit(rail.railCode, "SCENARIO_PRESET_APPLIED", { source: "global", preset });
      }
      return json(route, { scenarios: Object.values(scenarios) });
    }
    if (/^\/scenarios\/preset\/[^/]+\/[^/]+$/.test(path) && method === "POST") {
      const parts = path.split("/");
      const railCode = decodeURIComponent(parts[3] ?? "");
      const preset = decodeURIComponent(parts[4] ?? "");
      const current = scenarios[railCode] ?? makeScenario(railCode, railCode);
      scenarios[railCode] = {
        ...current,
        overallFailureChancePercent: preset === "healthy" || preset === "clean" ? 0 : 25,
        enabled: preset !== "outage",
      };
      pushAudit(railCode, "SCENARIO_PRESET_APPLIED", { source: "rail", preset });
      return json(route, { scenario: scenarios[railCode] });
    }
    if (/^\/scenarios\/[^/]+\/audit$/.test(path) && method === "GET") {
      const rail = decodeURIComponent(path.split("/")[2] ?? "");
      return json(route, { audit: auditByRail[rail] ?? [] });
    }
    if (/^\/scenarios\/[^/]+$/.test(path) && method === "PUT") {
      const railCode = decodeURIComponent(path.split("/")[2] ?? "");
      const merged = { ...scenarios[railCode], ...(body as object), railCode, gatewayCode: scenarios[railCode]?.gatewayCode ?? railCode };
      scenarios[railCode] = merged as any;
      pushAudit(railCode, "SCENARIO_UPDATED", body as Record<string, unknown>);
      return json(route, { scenario: merged });
    }

    // Statements
    if (path === "/statements" && method === "GET") {
      return json(route, { statements: STATEMENTS });
    }
    if (/^\/statements\/[^/]+\/download$/.test(path) && method === "POST") {
      const id = path.split("/")[2] ?? "";
      const row = STATEMENTS.find((item) => item.id === id);
      return route.fulfill({
        status: 200,
        contentType: "text/csv",
        headers: { "content-disposition": `attachment; filename="${row?.gateway_code ?? "cbl_lypay"}-statement.csv"` },
        body: "provider_reference,our_reference,amount,fee,currency,status,settled_at\nPRV-TEST-0002,PAY-TEST-0002,50.0000,0.5000,LYD,PAID,2026-12-17T09:05:00.000Z\n",
      });
    }
    if (path === "/statements/generate" && method === "POST") {
      const requestBody = (body ?? {}) as any;
      if (requestBody.format === "json") {
        const lines = [
          {
            provider_reference: "PRV-TEST-0002",
            our_reference: "PAY-TEST-0002",
            amount: "50.0000",
            fee: "0.5000",
            currency: "LYD",
            status: "PAID",
            settled_at: "2026-12-17T09:05:00.000Z",
          },
          {
            provider_reference: "PRV-TEST-0009",
            our_reference: "PAY-TEST-0009",
            amount: "15.0000",
            fee: "0.1500",
            currency: "USD",
            status: "PAID",
            settled_at: "2026-12-17T09:06:00.000Z",
          },
        ].filter((line) => !requestBody.currency || line.currency === String(requestBody.currency).toUpperCase());
        return json(route, {
          id: "stmt-new-json",
          gatewayCode: requestBody.gatewayCode,
          currency: requestBody.currency ?? "LYD",
          from: requestBody.from,
          to: requestBody.to,
          rows: lines.length,
          lines,
        });
      }
      return route.fulfill({
        status: 200,
        contentType: "text/csv",
        headers: { "content-disposition": `attachment; filename="${requestBody.gatewayCode}-statement.csv"` },
        body: "provider_reference,our_reference,amount,fee,currency,status,settled_at\nPRV-TEST-0002,PAY-TEST-0002,50.0000,0.5000,LYD,PAID,2026-12-17T09:05:00.000Z\n",
      });
    }

    // Explicitly reject unmocked portal routes instead of masking failures with `{ok:true}`.
    return json(route, { code: "UNMOCKED_PORTAL_ROUTE", message: `Unmocked portal route ${method} ${path}` }, 404);
  });
};

const assertNoHorizontalOverflow = async (page: Page): Promise<void> => {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1);
  expect(overflow).toBe(false);
};

test.describe("Fake Rails standalone tester portal", () => {
  test("login, dashboard readiness, pending actions and Arabic RTL switch", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await installMocks(page, calls);
    await page.goto("/login");
    await expect(page.getByRole("heading", { name: "Sign in to the tester portal" })).toBeVisible();
    await expect(page.locator(".v-application").first()).toBeVisible();
    await assertNoHorizontalOverflow(page);

    // Empty password -> localized inline validation, no network error page.
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByText("Enter your tester username and password")).toBeVisible();

    // Wrong password -> backend localized error via mock.
    const passwordWrapper = page.locator(".pg-field-wrapper").filter({ hasText: "Password" }).locator("input");
    await passwordWrapper.fill("wrong");
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByText("Invalid username or password")).toBeVisible();

    await passwordWrapper.fill("secret");
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page).toHaveURL(/\/dashboard$/);
    await expect(page.getByRole("heading", { name: "Dashboard & readiness" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Readiness checks" })).toBeVisible();
    await expect(page.getByText("Service readiness").first()).toBeVisible();
    await expect(page.getByText("PAY-TEST-0001").first()).toBeVisible();
    await expect(page.getByRole("link", { name: "Providers & docs" }).first()).toBeVisible();
    await expect(page.getByRole("link", { name: "Merchants & credentials" }).first()).toBeVisible();
    await expect(page.getByRole("link", { name: "Scenarios & chaos" }).first()).toBeVisible();
    await expect(page.getByRole("link", { name: "Webhooks" }).first()).toBeVisible();
    await assertNoHorizontalOverflow(page);

    // Manual action from pending card.
    await page.getByRole("button", { name: "Approve", exact: true }).click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path.endsWith("/action") && (call.body as any)?.action === "APPROVE")).toBe(true);

    // Switch to Arabic; Provider re-keys the tree and RTL is applied.
    await page.locator("[data-pg-language-trigger]").click();
    await page.locator('[data-locale-option="ar"]').click();
    await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
    await expect(page.getByRole("heading", { name: "لوحة التحكم والجاهزية" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "فحوصات الجاهزية" })).toBeVisible();
    await assertNoHorizontalOverflow(page);
  });

  test("providers catalogue and generated documentation viewer", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/providers");
    await expect(page.getByRole("heading", { name: "Providers & docs" })).toBeVisible();
    await expect(page.getByText("Provider contracts", { exact: true })).toBeVisible();
    await expect(page.getByText("Edfali").first()).toBeVisible();
    await expect(page.getByText("CBL LYPay").first()).toBeVisible();
    await assertNoHorizontalOverflow(page);

    // Search filter narrows the catalogue.
    const search = page.locator(".pg-field-wrapper").filter({ hasText: "Search providers" }).locator("input");
    await search.fill("cbl_lypay");
    await expect(page.getByText("CBL LYPay").first()).toBeVisible();
    await expect(page.getByText("Edfali", { exact: true })).toHaveCount(0);
    await search.fill("edfali");

    // Open Edfali detail page.
    await page.getByRole("link", { name: "Open docs" }).first().click();
    await expect(page).toHaveURL(/\/providers\/edfali$/);
    await expect(page.getByRole("heading", { name: "Edfali" })).toBeVisible();
    await expect(page.getByText("Contract summary")).toBeVisible();
    await expect(page.getByText("Edfali — Provider Contract").or(page.getByText("Two-step OTP_PULL payments with retryable OTP confirmation.")).first()).toBeVisible();
    await expect(page.getByRole("button", { name: "Download AsyncAPI" })).toBeVisible();
    const openApiDownload = page.waitForEvent("download");
    await page.getByRole("button", { name: "Download OpenAPI" }).click();
    expect((await openApiDownload).suggestedFilename()).toBe("edfali-openapi.json");

    // Structured endpoint catalogue from the manifest and runtime endpoint catalogue.
    await page.locator('[data-pg-tab="endpoints"]').click();
    await expect(page.getByRole("heading", { name: "Endpoint catalogue", level: 2 }).first()).toBeVisible();
    await expect(page.getByText("/verify").first()).toBeVisible();
    await expect(page.getByText("/credential/check").first()).toBeVisible();
    await expect(page.getByText("Runtime endpoint catalogue")).toBeVisible();

    // Structured auth/lifecycle/webhook tabs render manifest sections and markdown.
    await page.locator('[data-pg-tab="authentication"]').click();
    await expect(page.getByText("Authentication profiles").last()).toBeVisible();
    await expect(page.getByText("Inbound verification")).toBeVisible();
    await page.locator('[data-pg-tab="lifecycle"]').click();
    await expect(page.getByText("Lifecycle state machine")).toBeVisible();
    await page.locator('[data-pg-tab="webhooks"]').click();
    await expect(page.getByText("Webhook contract")).toBeVisible();
    await expect(page.getByText("Signature header").first()).toBeVisible();

    // OpenAPI JSON viewer from the runtime provider endpoint.
    await page.locator('[data-pg-tab="openapi"]').click();
    await expect(page.getByText(/"openapi": "3\.1\.0"/).first()).toBeVisible({ timeout: 10_000 });
    await expect(page.getByRole("button", { name: "Download" }).first()).toBeVisible();
    await expect.poll(() =>
      calls.some((call) => call.method === "GET" && call.path === "/providers/edfali/openapi.json"),
    ).toBe(true);
    await expect(page.getByText("Runtime contract manual")).toBeVisible();
    await expect(page.getByText("Runtime Edfali contract")).toBeVisible();
    await assertNoHorizontalOverflow(page);
  });

  test("accounts CRUD drawer, clearing pools and statement inclusion", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/accounts");
    await expect(page.getByRole("heading", { name: "Accounts & clearing" })).toBeVisible();
    await expect(page.getByText("0910000001").first()).toBeVisible();
    await expect(page.getByText("0910000002").first()).toBeVisible();
    await assertNoHorizontalOverflow(page);

    // Open detail drawer and inspect movements.
    await page.getByText("0910000001").first().click();
    await expect(page.getByText("Account fields")).toBeVisible();
    await expect(page.getByText("Edfali — High-Balance Test Account").first()).toBeVisible();
    await page.locator('[data-pg-tab="movements"]').click();
    await expect(page.getByText("Hold for payment")).toBeVisible();
    await page.getByRole("button", { name: "Close" }).first().click();

    // Create a test account through the modal.
    await page.getByRole("button", { name: "Create account" }).first().click();
    await expect(page.getByRole("heading", { name: "Create test account" })).toBeVisible();
    const dialog = page.getByRole("dialog");
    await dialog.locator(".pg-field-wrapper").filter({ hasText: /^Identifier$/ }).locator("input").fill("0910000999");
    await dialog.locator(".pg-field-wrapper").filter({ hasText: /^Holder name$/ }).locator("input").fill("Portal Tester Account");
    await dialog.getByRole("button", { name: "Create account" }).click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/accounts")).toBe(true);
    const createCall = calls.find((call) => call.method === "POST" && call.path === "/accounts");
    expect(createCall?.body).toMatchObject({ identifier: "0910000999", holderName: "Portal Tester Account", gatewayCode: "edfali" });

    // Clearing pools tab: preview statement and mark entries included.
    await page.locator('[data-pg-tab="clearing"]').click();
    await expect(page.getByRole("heading", { name: "Merchant clearing pools" })).toBeVisible();
    await expect(page.getByText("120.0000").first()).toBeVisible();
    await page.getByRole("button", { name: "Preview clearing statement" }).click();
    await expect(page.getByText("PAY-TEST-0002").first()).toBeVisible();
    await expect(page.getByText("50.0000").first()).toBeVisible();
    await page.getByPlaceholder("Reconciliation run ID").fill("run-mock-123");
    await page.getByRole("button", { name: "Mark statement included" }).click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/clearing/mark-included")).toBe(true);
    const includeCall = calls.find((call) => call.method === "POST" && call.path === "/clearing/mark-included");
    expect(includeCall?.body).toEqual({ entryIds: ["entry-1"], runId: "run-mock-123" });
  });

  test("scenarios editor saves full weights, presets and audit log", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/scenarios");
    await expect(page.getByRole("heading", { name: "Scenarios & chaos" })).toBeVisible();
    await expect(page.getByText("Edfali").first()).toBeVisible();
    await page.getByRole("button", { name: "Edit scenario" }).first().click();
    await expect(page.getByText("Core scenario")).toBeVisible();
    const chance = page.locator(".pg-field-wrapper").filter({ hasText: "Overall failure chance" }).locator('input[type="number"]').first();
    await chance.fill("35");
    await page.getByRole("button", { name: "Save scenario" }).click();
    await expect.poll(() => calls.some((call) => call.method === "PUT" && call.path === "/scenarios/edfali")).toBe(true);
    const saveCall = calls.find((call) => call.method === "PUT" && call.path === "/scenarios/edfali");
    const savedBody = saveCall?.body as any;
    expect(savedBody.overallFailureChancePercent).toBe(35);
    expect(Object.keys(savedBody.failureModeWeights)).toHaveLength(10);
    expect(savedBody.phaseBreakdown).toHaveProperty("submitFailWeight");
    expect(savedBody.webhookBehavior).toHaveProperty("corruptSignatureChancePercent");

    await page.locator('[data-pg-tab="audit"]').click();
    await expect(page.getByText("SCENARIO_UPDATED").first()).toBeVisible();
    await expect(page.getByText("tester_admin").first()).toBeVisible();
    await page.getByRole("button", { name: "Close" }).first().click();

    await page.getByRole("button", { name: "Flaky" }).first().click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/scenarios/global/flaky")).toBe(true);
  });

  test("webhooks inspect, tampered replay and composer firing", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/webhooks");
    await expect(page.getByRole("heading", { name: "Webhooks" })).toBeVisible();
    await expect(page.getByText("Sent").first()).toBeVisible();
    await expect(page.getByText("Signature profiles").or(page.getByText("Provider signature profiles"))).toBeVisible();

    // Inspect delivery drawer.
    await page.getByRole("button", { name: "Inspect" }).first().click();
    await expect(page.getByRole("heading", { name: "Webhook delivery detail" })).toBeVisible();
    await expect(page.getByText("Request headers").last()).toBeVisible();
    await page.getByRole("button", { name: "Close" }).first().click();

    // Row menu -> replay tampered.
    await page.locator('button[aria-label="Row actions"]').first().click();
    await page.getByRole("menuitem", { name: "Replay tampered" }).click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/webhooks/deliv-1/replay" && call.search.includes("tamper=true"))).toBe(true);

    // Compose a webhook with a forged signature.
    await page.getByRole("button", { name: "Compose webhook" }).first().click();
    await expect(page.getByText("Compose webhook").last()).toBeVisible();
    const forgeSwitch = page.getByRole("switch", { name: "Forge / corrupt signature (100%)" });
    await forgeSwitch.click({ force: true });
    await expect(forgeSwitch).toHaveAttribute("aria-checked", "true");
    await page.getByRole("button", { name: "Fire webhook" }).click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path.endsWith("/fire"))).toBe(true);
    const fireCall = calls.find((call) => call.method === "POST" && call.path.endsWith("/fire"));
    expect(fireCall?.body).toMatchObject({ corruptSignatureChancePercent: 100, event: "payment.paid" });
  });

  test("statements use canonical gateway codes and download JSON/CSV", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/statements");
    await expect(page.getByRole("heading", { name: "Statements", exact: true })).toBeVisible();
    await expect(page.getByText("cbl_lypay").first()).toBeVisible();
    await expect(page.getByText("Stored statements are generated on demand; the latest list fetch is shown here.")).toBeVisible();

    // Provider autocomplete exposes canonical gateway codes.
    await page.getByRole("combobox", { name: "Provider / gateway code" }).click();
    await expect(page.getByRole("option", { name: "CBL LYPay · cbl_lypay" })).toBeVisible();
    await expect(page.getByRole("option", { name: "Evo Pay · evo_pay" })).toBeVisible();
    await page.getByRole("option", { name: "CBL LYPay · cbl_lypay" }).click();

    // JSON preview.
    await page.getByRole("combobox", { name: "Format" }).click();
    await page.getByRole("option", { name: "JSON", exact: true }).click();
    const jsonDownload = page.waitForEvent("download");
    await page.getByRole("button", { name: "Generate & preview JSON" }).click();
    await expect(page.getByText("Statement JSON preview")).toBeVisible();
    await expect(page.getByText("PRV-TEST-0002").first()).toBeVisible();
    const jsonAction = calls.find((call) => call.method === "POST" && call.path === "/statements/generate");
    expect(jsonAction?.body).toMatchObject({ gatewayCode: "cbl_lypay", format: "json" });
    expect((await jsonDownload).suggestedFilename()).toBe("cbl_lypay-statement.json");
    await page.getByRole("button", { name: "Close" }).first().click();

    // CSV download.
    await page.getByRole("combobox", { name: "Format" }).click();
    await page.getByRole("option", { name: "CSV", exact: true }).click();
    const csvDownload = page.waitForEvent("download");
    await page.getByRole("button", { name: "Generate & download" }).click();
    const csv = await csvDownload;
    expect(csv.suggestedFilename()).toBe("cbl_lypay-statement.csv");
  });

  test("transactions filters, wire logs, hosted helper and manual actions", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/transactions");
    await expect(page.getByRole("heading", { name: "Transactions", exact: true })).toBeVisible();
    await expect(page.getByText("PAY-TEST-0001").first()).toBeVisible();
    await expect(page.getByText("CBL LYPay").first()).toBeVisible();
    await assertNoHorizontalOverflow(page);

    // Filter by reference.
    await page.getByPlaceholder("Our, provider or network reference").fill("PAY-TEST-0001");
    await page.getByRole("button", { name: "Search" }).click();
    await expect.poll(() =>
      calls.some((call) => call.method === "GET" && call.path === "/transactions" && call.search.includes("reference=PAY-TEST-0001")),
    ).toBe(true);

    // Open the drawer (click a plain status cell, not the copyable reference button).
    await page.locator("tr.table-data-row").first().getByText("Awaiting action").click();
    await expect(page.getByRole("heading", { name: "PAY-TEST-0001" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Pinned transaction fields" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Manual FSM-safe actions" })).toBeVisible();

    // Wire logs are redacted wire payloads.
    await page.locator('[data-pg-tab="wire"]').click();
    await expect(page.getByText("Wire logs are redacted by the service before being returned to the portal.")).toBeVisible();
    await expect(page.getByText("Request headers (redacted)").first()).toBeVisible();
    await expect(page.getByText("/verify").first()).toBeVisible();

    // Hosted session and checkout helper.
    await page.locator('[data-pg-tab="hosted"]').click();
    await expect(page.getByText("Hosted checkout session")).toBeVisible();
    await expect(page.getByText("Checkout helper")).toBeVisible();
    await expect(page.getByText("0910000001").first()).toBeVisible();
    await expect(page.getByRole("button", { name: "Approve push or QR" })).toBeVisible();
    await expect.poll(() => calls.some((call) => call.method === "GET" && call.path.startsWith("/hosted/session/"))).toBe(true);

    // Manual action from overview.
    await page.locator('[data-pg-tab="overview"]').click();
    await page.getByRole("button", { name: "Approve", exact: true }).click();
    await expect.poll(() =>
      calls.some((call) => call.method === "POST" && call.path.includes("/transactions/") && call.path.endsWith("/action")),
    ).toBe(true);
  });

  test("merchants derive simulated merchants, personas, credentials issue/rotate/revoke", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/merchants");
    await expect(page.getByRole("heading", { name: "Merchants & credentials" })).toBeVisible();
    await expect(page.getByText("Simulated merchants", { exact: true }).first()).toBeVisible();
    await expect(page.getByText("frk_testkey1").first()).toBeVisible();
    await expect(page.getByText("frk_testkey2").first()).toBeVisible();
    await expect(page.getByText("22222222-2222-4222-8222-222222222222").first()).toBeVisible();
    await expect(page.getByText("Seeded personas")).toBeVisible({ timeout: 10_000 });
    await expect(page.getByText("Magic inputs").last()).toBeVisible();
    await expect(page.getByText("000000").first()).toBeVisible();
    await assertNoHorizontalOverflow(page);

    // Issue a credential.
    await page.getByRole("button", { name: "Issue credential" }).first().click();
    await expect(page.getByRole("heading", { name: "Issue provider credential" })).toBeVisible();
    const dialog = page.getByRole("dialog");
    await dialog.locator(".pg-field-wrapper").filter({ hasText: /^Label \(optional\)$/ }).locator("input").fill("E2E key");
    await dialog.getByRole("button", { name: "Issue credential" }).click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/credentials")).toBe(true);
    const issueCall = calls.find((call) => call.method === "POST" && call.path === "/credentials");
    expect(issueCall?.body).toMatchObject({ provider: "edfali", scheme: "API_KEY", label: "E2E key" });
    await expect(page.getByRole("heading", { name: "Credential secret issued" })).toBeVisible();
    await expect(page.getByText("frs_secret_once").first()).toBeVisible();
    await page.getByRole("button", { name: "Done" }).click();

    // Rotate first credential (confirm dialog).
    await page.getByRole("button", { name: "Rotate" }).first().click();
    await expect(page.getByRole("heading", { name: "Rotate credential" })).toBeVisible();
    await page.getByRole("dialog").getByRole("button", { name: "Rotate", exact: true }).click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/credentials/cred-1/rotate")).toBe(true);
    await expect(page.getByText("frs_rotated_secret").first()).toBeVisible();
    await page.getByRole("button", { name: "Done" }).click();

    // Revoke via row actions menu.
    await page.locator('button[aria-label="Row actions"]').first().click();
    await page.getByRole("menuitem", { name: "Revoke" }).click();
    await expect(page.getByRole("heading", { name: "Revoke credential" })).toBeVisible();
    await page.getByRole("dialog").getByRole("button", { name: "Revoke", exact: true }).click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/credentials/cred-1/revoke")).toBe(true);
  });

  test("hosted redirect and widget pages render localized tester controls", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await installMocks(page, calls);
    await page.goto(`/hosted/redirect/${TX_ONE.id}`);
    await expect(page.getByText("Edfali")).toBeVisible();
    await expect(page.getByText("PAY-TEST-0001").first()).toBeVisible();
    await expect(page.getByRole("button", { name: "Approve and redirect" })).toBeVisible();
    await page.locator('button[aria-label="Row actions"]').click();
    await expect(page.getByRole("menuitem", { name: "Customer cancel" })).toBeVisible();
    await page.keyboard.press("Escape");
    await assertNoHorizontalOverflow(page);

    await page.goto("/hosted/widget-frame?MerchantReference=PAY-TEST-0001&AmountTrxn=25.00&rail=moamalat");
    await expect(page.getByText("Moamalat Lightbox")).toBeVisible();
    await expect(page.getByRole("button", { name: "Complete card payment" })).toBeVisible();
    await expect(page.getByText("PAY-TEST-0001").first()).toBeVisible();
    await assertNoHorizontalOverflow(page);
  });

  test("mobile shell navigation drawer, RTL layout and logout", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await page.setViewportSize({ width: 390, height: 844 });
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/dashboard");
    await expect(page.getByRole("heading", { name: "Dashboard & readiness" })).toBeVisible();
    await assertNoHorizontalOverflow(page);

    await page.getByRole("button", { name: "Toggle navigation" }).click();
    const drawer = page.locator("#pg-navigation-drawer");
    await expect(drawer).toBeVisible();
    await drawer.getByRole("link", { name: "Accounts & clearing" }).click();
    await expect(page).toHaveURL(/\/accounts$/);
    await expect(page.getByRole("heading", { name: "Accounts & clearing" })).toBeVisible();
    await expect(drawer).toBeHidden();
    await assertNoHorizontalOverflow(page);

    await page.locator("[data-pg-language-trigger]").click();
    await page.locator('[data-locale-option="ar"]').click();
    await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
    await expect(page.getByRole("heading", { name: "الحسابات والمقاصة" })).toBeVisible();
    await assertNoHorizontalOverflow(page);

    await page.getByRole("banner").getByRole("button", { name: "تسجيل الخروج" }).click();
    await expect(page).toHaveURL(/\/login$/);
    expect(await page.evaluate(() => window.localStorage.getItem("fake-rails-token"))).toBeNull();
  });

  test("diagnostics and help pages render in English and Arabic", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/diagnostics");
    await expect(page.getByRole("heading", { name: "Diagnostics & health" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Readiness checks" })).toBeVisible();
    await expect(page.getByText("fake-rails-back · ready · sqlite · schema 7/7").first()).toBeVisible();
    await expect(page.getByText("Auto-approval loop").first()).toBeVisible();
    await expect(page.getByText("42 ticks", { exact: false }).first()).toBeVisible();
    await expect(page.getByText("Idempotency completed").first()).toBeVisible();
    await assertNoHorizontalOverflow(page);

    await page.getByRole("link", { name: "Help & glossary" }).first().click();
    await expect(page.getByRole("heading", { name: "Help & glossary" })).toBeVisible();
    await expect(page.getByText("Emulated providers only")).toBeVisible();
    await expect(page.getByText("Finite state machine (FSM)")).toBeVisible();

    await page.locator("[data-pg-language-trigger]").click();
    await page.locator('[data-locale-option="ar"]').click();
    await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
    await expect(page.getByRole("heading", { name: "المساعدة والمصطلحات" })).toBeVisible();
    await expect(page.getByText("مستوى التنفيذ").first()).toBeVisible();
    await assertNoHorizontalOverflow(page);
  });

  test("captured refund, open capture/void and gated async helper actions", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/transactions");
    await expect(page.getByRole("heading", { name: "Transactions", exact: true })).toBeVisible();

    // Captured (PAID) transaction shows a refund form and no open-state capture/void buttons.
    await page
      .locator("tr.table-data-row")
      .filter({ hasText: "PAY-TEST-0002" })
      .getByText("Paid")
      .click();
    await expect(page.getByRole("heading", { name: "PAY-TEST-0002" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Approve", exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Capture", exact: true })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Void", exact: true })).toHaveCount(0);
    await page.getByRole("textbox", { name: "Refund amount" }).fill("12.5");
    await page.getByRole("button", { name: "Refund", exact: true }).click();
    await expect.poll(() =>
      calls.some(
        (call) =>
          call.method === "POST" &&
          call.path === `/transactions/${TX_TWO.id}/action` &&
          (call.body as any)?.action === "REFUND" &&
          (call.body as any)?.amount === "12.5",
      ),
    ).toBe(true);
    await page.getByRole("button", { name: "Close" }).first().click();

    // Open transaction exposes Capture and Void.
    await page
      .locator("tr.table-data-row")
      .filter({ hasText: "PAY-TEST-0001" })
      .getByText("Awaiting action")
      .click();
    await expect(page.getByRole("heading", { name: "PAY-TEST-0001" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Capture", exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: "Void", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Void", exact: true }).click();
    await expect.poll(() =>
      calls.some(
        (call) =>
          call.method === "POST" &&
          call.path === `/transactions/${TX_ONE.id}/action` &&
          (call.body as any)?.action === "VOID",
      ),
    ).toBe(true);
    await page.getByRole("button", { name: "Capture", exact: true }).click();
    await expect.poll(() =>
      calls.some(
        (call) =>
          call.method === "POST" &&
          call.path === `/transactions/${TX_ONE.id}/action` &&
          (call.body as any)?.action === "CAPTURE",
      ),
    ).toBe(true);

    // Hosted helper: sync/OTP attempt cannot simulate QR/push approval but can fire a pure webhook.
    await page.locator('[data-pg-tab="hosted"]').click();
    await expect(page.getByText("QR and push approval simulation is available only for open async collection modes; webhook-only actions remain available.")).toBeVisible();
    await expect(page.getByRole("button", { name: "Approve push or QR" })).toBeDisabled();
    await expect(page.getByRole("button", { name: "Decline push or QR" })).toBeDisabled();
    await page.getByRole("button", { name: "Fire webhook now" }).click();
    await expect.poll(() =>
      calls.some(
        (call) =>
          call.method === "POST" &&
          call.path === "/checkout-helper/PAY-TEST-0001/simulate-action" &&
          (call.body as any)?.action === "FIRE_WEBHOOK_NOW",
      ),
    ).toBe(true);
  });

  test("statements send merchant/currency filters, preserve zero variance and download stored rows", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/statements");
    await expect(page.getByRole("heading", { name: "Statements", exact: true })).toBeVisible();
    await page.getByRole("combobox", { name: "Provider / gateway code" }).click();
    await page.getByRole("option", { name: "CBL LYPay · cbl_lypay" }).click();
    await page.getByRole("combobox", { name: "Format" }).click();
    await page.getByRole("option", { name: "JSON", exact: true }).click();
    await page.getByRole("textbox", { name: "Merchant ID (optional)" }).fill("22222222-2222-4222-8222-222222222222");
    await page.getByRole("spinbutton", { name: "Fee variance amount" }).fill("0");
    const jsonDownload = page.waitForEvent("download");
    await page.getByRole("button", { name: "Generate & preview JSON" }).click();
    await expect(page.getByText("Statement JSON preview")).toBeVisible();
    await expect(page.getByText("PRV-TEST-0002").first()).toBeVisible();
    await jsonDownload;
    const generateCall = calls.find((call) => call.method === "POST" && call.path === "/statements/generate");
    expect(generateCall?.body).toMatchObject({
      gatewayCode: "cbl_lypay",
      format: "json",
      merchantId: "22222222-2222-4222-8222-222222222222",
      currency: "LYD",
      anomalies: { feeVarianceAmount: 0 },
    });
    expect((generateCall?.body as any)?.anomalies?.feeVarianceAmount).toBe(0);
    await page.getByRole("button", { name: "Close" }).first().click();

    const generateCountBefore = calls.filter((call) => call.path === "/statements/generate").length;
    const storedDownload = page.waitForEvent("download");
    await page.getByRole("button", { name: "Download again" }).first().click();
    const download = await storedDownload;
    expect(download.suggestedFilename()).toBe("cbl_lypay-statement.csv");
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/statements/stmt-1/download")).toBe(true);
    expect(calls.filter((call) => call.path === "/statements/generate").length).toBe(generateCountBefore);
  });

  test("scenario audit starts empty and grows from real mutations", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls);
    await page.goto("/scenarios");
    await expect(page.getByRole("heading", { name: "Scenarios & chaos" })).toBeVisible();
    await page.getByRole("button", { name: "Edit scenario" }).first().click();
    await page.locator('[data-pg-tab="audit"]').click();
    await expect(page.getByText("No audit entries for this rail yet.")).toBeVisible();
    await page.locator('[data-pg-tab="editor"]').click();
    await page.getByRole("button", { name: "Save scenario" }).click();
    await expect.poll(() => calls.some((call) => call.method === "PUT" && call.path === "/scenarios/edfali")).toBe(true);
    await page.locator('[data-pg-tab="audit"]').click();
    await expect(page.getByText("SCENARIO_UPDATED").first()).toBeVisible();
    await expect(page.getByText("tester_admin").first()).toBeVisible();
    await page.getByRole("button", { name: "Close" }).first().click();
    await page.getByRole("button", { name: "Flaky" }).first().click();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/scenarios/global/flaky")).toBe(true);
    const auditFetches = calls.filter((call) => call.path.endsWith("/audit")).length;
    expect(auditFetches).toBeGreaterThanOrEqual(2);
  });

  test("send-now reports real FAILED delivery state, hosted plane query is forwarded and widget failure is surfaced", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls, {
      sendNowDelivery: { ...DELIVERY, id: "deliv-1", state: "FAILED", error: "connection refused", response_status: 502 },
    });
    await page.goto("/webhooks");
    await expect(page.getByRole("heading", { name: "Webhooks" })).toBeVisible();
    await page.locator('button[aria-label="Row actions"]').first().click();
    await page.getByRole("menuitem", { name: "Send now" }).click();
    await expect(page.getByText("Delivery failed: connection refused")).toBeVisible();
    await expect.poll(() => calls.some((call) => call.method === "POST" && call.path === "/webhooks/deliv-1/send-now")).toBe(true);

    // Hosted redirect keeps the execution plane query parameter on session and action calls.
    await page.route("https://shop.example/**", (route) =>
      route.fulfill({ status: 200, contentType: "text/html", body: "<html><body>returned</body></html>" }),
    );
    await page.goto(`/hosted/redirect/${TX_ONE.id}?plane=LIVE`);
    await expect(page.getByRole("button", { name: "Approve and redirect" })).toBeVisible();
    const redirectNavigation = page.waitForURL("https://shop.example/**");
    await page.getByRole("button", { name: "Approve and redirect" }).click();
    await redirectNavigation;
    await expect.poll(() =>
      calls.some(
        (call) =>
          call.method === "POST" &&
          call.path === `/hosted/session/${TX_ONE.id}/action` &&
          call.search.includes("plane=LIVE"),
      ),
    ).toBe(true);
    const sessionCall = calls.find((call) => call.method === "GET" && call.path === `/hosted/session/${TX_ONE.id}`);
    expect(sessionCall?.search).toContain("plane=LIVE");

    // Widget: failed server approval surfaces an error and never emits PAID; explicit spoof still emits.
    await page.addInitScript(() => {
      (window as any).__FAKE_RAILS_CONFIG__ = {
        checkoutOrigin: window.location.origin,
        checkoutOriginAllowlist: [window.location.origin],
      };
      (window as any).__postedMessages = [];
      window.addEventListener("message", (event) => {
        (window as any).__postedMessages.push({ data: event.data, origin: event.origin });
      });
    });
    await page.route("**/portal-api/hosted/session/*/action", (route) =>
      route.fulfill({ status: 500, contentType: "application/json", body: JSON.stringify({ code: "SERVER_ERROR", message: "simulated failure" }) }),
    );
    await page.goto("/hosted/widget-frame?MerchantReference=PAY-TEST-0001&AmountTrxn=25.00&rail=moamalat");
    await expect(page.getByText("Moamalat Lightbox")).toBeVisible();
    await page.getByRole("button", { name: "Complete card payment" }).click();
    await expect(page.getByText("The Fake Rails service returned an internal error.")).toBeVisible();
    expect(await page.evaluate(() => (window as any).__postedMessages.length)).toBe(0);
    await page.locator('button[aria-label="Row actions"]').click();
    await page.getByRole("menuitem", { name: "Spoof browser callback without server payment" }).click();
    await expect.poll(() => page.evaluate(() => (window as any).__postedMessages.length)).toBe(1);
    expect(await page.evaluate(() => (window as any).__postedMessages[0].data.type)).toBe("fake-rails:complete");
  });

  test("diagnostics surfaces 503 /ready bodies with store, schema, queues and loops", async ({ page }) => {
    const calls: CapturedCall[] = [];
    await seedSession(page, "en");
    await installMocks(page, calls, {
      readyStatus: 503,
      readyPayload: {
        status: "not_ready",
        ready: false,
        service: "fake-rails-back",
        executionPlane: "SANDBOX",
        providerAuthRequired: true,
        store: { mode: "postgres", engine: "postgres", schemaVersion: 5, latestSchemaVersion: 7, supported: true },
        storeMode: "postgres",
        schemaVersion: 5,
        latestSchemaVersion: 7,
        catalog: { engine: "postgres", latestSchemaVersion: 7, migrationModel: "versioned-forward-only" },
        loops: {
          autoApproval: { enabled: true, ticks: 7, lastRunAtMs: 1797507600000 },
          holdSweep: { enabled: false, ticks: 2, lastRunAtMs: 0 },
        },
        queues: {
          webhooksQueued: 4,
          webhooksFailed: 2,
          idempotencyInProgress: 1,
          idempotencyCompleted: 0,
          pendingTransactions: 3,
        },
        metrics: { railRequests: 9, socketResets: 1, sseClients: 0 },
        at: "2026-12-17T09:00:00.000Z",
      },
    });
    await page.goto("/diagnostics");
    await expect(page.getByRole("heading", { name: "Diagnostics & health" })).toBeVisible();
    await expect(page.getByText("Service not ready")).toBeVisible();
    await expect(page.getByText("fake-rails-back · not_ready · postgres · schema 5/7 · HTTP 503").first()).toBeVisible();
    await expect(page.getByText("Idempotency in progress").first()).toBeVisible();
    await expect(page.getByText("Auto-approval loop").first()).toBeVisible();
    expect(calls.some((call) => call.path === "/health")).toBe(false);
  });
});
