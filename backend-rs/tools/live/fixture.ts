/**
 * The minimal live-shadow fixture, written with the real PostgreSQL schema.
 *
 * Everything here is seeded through ordinary `INSERT`s against the migrated core database, so
 * the Rust handlers see the same enums, defaults, triggers and foreign keys they see in
 * production. The values are deliberately small:
 *
 *   staff admin (COMPLIANCE, bcrypt password, no MFA)
 *   merchant (ACTIVE, VERIFIED) → merchant user (MERCHANT_ADMIN)
 *   wallet (LYD, ACTIVE) → gl account (MERCHANT_WALLET, 1 shard, trigger creates the shard row)
 *   application (ACTIVE) → API token (LIVE, link:read + payment:read)
 *   gateway (LIVE, VERIFIED) → gateway version / rail / rail route / PLATFORM credential set
 *   commission profile (FLAT 5.0000 LYD) → payment link (100.0000 LYD) → attempt group
 *   AWAITING_CUSTOMER payment attempt (so the public attempt/SSE routes are real, not mocked)
 *   platform settings: communication.email (merchant login gate) + checkout.support_config
 *
 * No secret is embedded in this file: passwords, the API token and the KMS key are generated at
 * run time, and only their hashes (bcrypt / SHA-256) reach the database.
 */

import crypto from "node:crypto";

export interface FixtureIds {
  runId: string;
  staffUserId: string;
  merchantUserId: string;
  merchantId: string;
  glAccountId: string;
  walletId: string;
  applicationId: string;
  accessTokenId: string;
  linkId: string;
  linkKey: string;
  gatewayId: string;
  gatewayVersionId: string;
  railId: string;
  railCode: string;
  routeId: string;
  credentialSetId: string;
  commissionProfileId: string;
  attemptGroupId: string;
  attemptId: string;
  attemptReference: string;
  staffEmail: string;
  merchantEmail: string;
  merchantTradeName: string;
  applicationName: string;
  gatewayCode: string;
}

export interface FixtureSecrets {
  staffPassword: string;
  merchantPassword: string;
  staffPasswordHash: string;
  merchantPasswordHash: string;
  apiToken: string;
  apiTokenHash: string;
  kmsMasterKey: string;
}

export interface FixtureExpectations {
  staffUsers: number;
  merchantUsers: number;
  merchants: number;
  wallets: number;
  glShards: number;
  applications: number;
  accessTokens: number;
  gateways: number;
  gatewayVersions: number;
  rails: number;
  railRoutes: number;
  credentialSets: number;
  commissionProfiles: number;
  paymentLinks: number;
  attemptGroups: number;
  paymentAttempts: number;
  platformSettings: number;
}

export interface Fixture {
  ids: FixtureIds;
  secrets: FixtureSecrets;
  statements: string[];
  expect: FixtureExpectations;
}

/* ------------------------------------------------------------------ helpers */

export const sha256Hex = (value: string | Uint8Array): string =>
  crypto.createHash("sha256").update(value).digest("hex");

/** 32 random bytes in the API-token payload shape. */
export const randomTokenBytes = (): Buffer => crypto.randomBytes(32);

export const randomApiToken = (): string =>
  `pg_live_${randomTokenBytes().toString("base64url")}`;

export const randomSecret = (bytes = 24): string =>
  crypto.randomBytes(bytes).toString("base64url");

/** A single-quoted SQL literal. Every fixture value is generated, this is defence in depth. */
export const sqlLiteral = (value: string): string => `'${value.replaceAll("'", "''")}'`;

const uuid = (value: string): string => sqlLiteral(value);
const text = (value: string): string => sqlLiteral(value);
const json = (value: unknown): string => `${sqlLiteral(JSON.stringify(value))}::jsonb`;
const enumValue = (value: string, type: string): string =>
  `${sqlLiteral(value)}::"${type}"`;
const number = (value: number): string => String(value);
const raw = (expression: string): string => expression;

/** `INSERT INTO "<table>" (...) VALUES (...)`, with values already rendered as SQL. */
const insert = (table: string, values: Record<string, string>): string => {
  const columns = Object.keys(values);
  return (
    `INSERT INTO "${table}" (${columns.map((column) => `"${column}"`).join(", ")}) ` +
    `VALUES (${columns.map((column) => values[column]).join(", ")});`
  );
};

/* ------------------------------------------------------------------ hashing */

let passwordCost = 10;

/**
 * bcrypt, exactly the algorithm the Rust verifier uses (`bcrypt::verify`, cost 12 in production).
 * Cost 10 keeps the smoke run fast; the verifier reads the cost from the hash, so the hash shape
 * and success path are identical.
 */
const hashPassword = async (password: string): Promise<string> => {
  // Bun's bcrypt implementation returns `$2b$<cost>$...`, which the Rust `bcrypt` crate verifies.
  const hash = await Bun.password.hash(password, { algorithm: "bcrypt", cost: passwordCost });
  if (!hash.startsWith("$2")) {
    throw new Error(`BCRYPT_HASH_UNEXPECTED: ${hash.slice(0, 7)}`);
  }
  return hash;
};

/* ---------------------------------------------------------------- generation */

export interface BuildFixtureOptions {
  runId: string;
  /** Suffix appended to the generated trade/application names, for readable evidence. */
  label?: string;
}

export const buildFixture = async (options: BuildFixtureOptions): Promise<Fixture> => {
  const { runId } = options;
  const suffix = (options.label ?? runId).replace(/[^A-Za-z0-9]+/g, "-").slice(0, 16);
  const upper = runId.toUpperCase();
  const tradeName = `Live Shadow Merchant ${suffix}`;
  const applicationName = `Live Shadow App ${suffix}`;
  const gatewayCode = `LSHADOW_GW_${upper}`;
  const railCode = `LSHADOW_${upper}`;

  const ids: FixtureIds = {
    runId,
    staffUserId: crypto.randomUUID(),
    merchantUserId: crypto.randomUUID(),
    merchantId: crypto.randomUUID(),
    glAccountId: crypto.randomUUID(),
    walletId: crypto.randomUUID(),
    applicationId: crypto.randomUUID(),
    accessTokenId: crypto.randomUUID(),
    linkId: crypto.randomUUID(),
    linkKey: `pl_live_shadow_${runId}`,
    gatewayId: crypto.randomUUID(),
    gatewayVersionId: crypto.randomUUID(),
    railId: crypto.randomUUID(),
    railCode,
    routeId: crypto.randomUUID(),
    credentialSetId: crypto.randomUUID(),
    commissionProfileId: crypto.randomUUID(),
    attemptGroupId: crypto.randomUUID(),
    attemptId: crypto.randomUUID(),
    attemptReference: `LSHADOW-${upper}-0001`,
    staffEmail: `staff+${runId}@live-shadow.test`,
    merchantEmail: `merchant+${runId}@live-shadow.test`,
    merchantTradeName: tradeName,
    applicationName,
    gatewayCode,
  };

  const staffPassword = randomSecret();
  const merchantPassword = randomSecret();
  const apiToken = randomApiToken();
  const secrets: FixtureSecrets = {
    staffPassword,
    merchantPassword,
    staffPasswordHash: await hashPassword(staffPassword),
    merchantPasswordHash: await hashPassword(merchantPassword),
    apiToken,
    apiTokenHash: sha256Hex(apiToken),
    // Sessions are signed with this key; it is ephemeral and never written to the report.
    kmsMasterKey: crypto.randomBytes(32).toString("hex"),
  };

  const staffAuthorities = {
    "merchant:read": true,
    "merchant:write": true,
    "payment:read": true,
    "link:read": true,
    "gateway:read": true,
    "user:read": true,
    "finance:read": true,
    "settings:read": true,
    "report:review": true,
  };
  const merchantAuthorities = {
    "merchant:read": true,
    "merchant:write": true,
    "payment:read": true,
    "link:read": true,
    "link:write": true,
  };

  const statements: string[] = [];

  /* users --------------------------------------------------------------- */
  statements.push(
    insert("users", {
      id: uuid(ids.staffUserId),
      updated_at: raw("now()"),
      email: text(ids.staffEmail),
      password_hash: text(secrets.staffPasswordHash),
      role: enumValue("COMPLIANCE", "UserRole"),
      authorities_map: json(staffAuthorities),
      app_scope_ids: "NULL",
      is_maker: "true",
      is_checker: "true",
      mfa_required: "false",
      status: enumValue("ACTIVE", "UserStatus"),
    }),
  );

  /* merchant / wallet / application ------------------------------------- */
  statements.push(
    insert("merchants", {
      id: uuid(ids.merchantId),
      updated_at: raw("now()"),
      legal_name: text(`Live Shadow Legal ${suffix}`),
      trade_name: text(tradeName),
      status: enumValue("ACTIVE", "MerchantStatus"),
      kyb_status: enumValue("VERIFIED", "KybStatus"),
      risk_tier: enumValue("STANDARD", "RiskTier"),
      onboarding_channel: text("DIRECT"),
      country: text("LY"),
      activated_at: raw("now()"),
      contact_email: text("ops@live-shadow.test"),
    }),
  );
  // The merchant user comes after the merchant: users.merchant_id is a foreign key.
  statements.push(
    insert("users", {
      id: uuid(ids.merchantUserId),
      updated_at: raw("now()"),
      merchant_id: uuid(ids.merchantId),
      email: text(ids.merchantEmail),
      password_hash: text(secrets.merchantPasswordHash),
      role: enumValue("MERCHANT_ADMIN", "UserRole"),
      authorities_map: json(merchantAuthorities),
      app_scope_ids: "NULL",
      is_maker: "true",
      is_checker: "false",
      mfa_required: "false",
      status: enumValue("ACTIVE", "UserStatus"),
    }),
  );
  statements.push(
    insert("gl_accounts", {
      id: uuid(ids.glAccountId),
      updated_at: raw("now()"),
      account_type: enumValue("MERCHANT_WALLET", "GlAccountType"),
      currency: text("LYD"),
      shard_count: number(1),
    }),
  );
  statements.push(
    insert("wallets", {
      id: uuid(ids.walletId),
      updated_at: raw("now()"),
      merchant_id: uuid(ids.merchantId),
      gl_account_id: uuid(ids.glAccountId),
      currency: text("LYD"),
      name: text("Live Shadow Wallet"),
      status: enumValue("ACTIVE", "WalletStatus"),
    }),
  );
  statements.push(
    insert("applications", {
      id: uuid(ids.applicationId),
      updated_at: raw("now()"),
      merchant_id: uuid(ids.merchantId),
      name: text(applicationName),
      assigned_wallet_id: uuid(ids.walletId),
      status: enumValue("ACTIVE", "ApplicationStatus"),
    }),
  );
  statements.push(
    insert("access_tokens", {
      id: uuid(ids.accessTokenId),
      updated_at: raw("now()"),
      merchant_id: uuid(ids.merchantId),
      application_id: uuid(ids.applicationId),
      name: text("Live Shadow API token"),
      token_hash: text(secrets.apiTokenHash),
      last_four: text(secrets.apiToken.slice(-4)),
      scopes: json(["link:read", "payment:read"]),
      env: enumValue("LIVE", "GatewayEnvironmentType"),
      expires_at: raw("now() + interval '2 days'"),
    }),
  );

  /* gateway / rail / route / credential / commission --------------------- */
  statements.push(
    insert("gateways", {
      id: uuid(ids.gatewayId),
      updated_at: raw("now()"),
      code: text(gatewayCode),
      name: text(`Live Shadow Gateway ${upper}`),
      operator: text("Live Shadow"),
      country: text("LY"),
      aliases: json([]),
      kind: enumValue("DIRECT", "GatewayKind"),
      status: enumValue("LIVE", "GatewayStatus"),
      verification_state: enumValue("VERIFIED", "GatewayVerificationState"),
      risk_class: enumValue("NORMAL", "GatewayRiskClass"),
    }),
  );
  statements.push(
    insert("gateway_versions", {
      id: uuid(ids.gatewayVersionId),
      updated_at: raw("now()"),
      gateway_id: uuid(ids.gatewayId),
      version_number: number(1),
      snapshot_ciphertext: text(JSON.stringify({ liveShadow: true })),
      content_hash: text(sha256Hex(`live-shadow-gateway:${runId}`)),
      state: enumValue("LIVE", "GatewayVersionState"),
      created_by: uuid(ids.staffUserId),
    }),
  );
  statements.push(
    `UPDATE "gateways" SET "active_version_id" = ${uuid(ids.gatewayVersionId)} ` +
      `WHERE "id" = ${uuid(ids.gatewayId)};`,
  );
  statements.push(
    insert("rails", {
      id: uuid(ids.railId),
      updated_at: raw("now()"),
      code: text(railCode),
      name_ar: text("مسار الظل"),
      name_en: text(`Live Shadow Rail ${upper}`),
      collection_mode: enumValue("OTP_PULL", "CollectionMode"),
      currency: text("LYD"),
      capabilities: json({}),
      display_order: number(1),
      blocked: "false",
    }),
  );
  statements.push(
    insert("rail_routes", {
      id: uuid(ids.routeId),
      updated_at: raw("now()"),
      rail_id: uuid(ids.railId),
      gateway_id: uuid(ids.gatewayId),
      credential_policy: enumValue("PLATFORM", "CredentialPolicy"),
      priority: number(0),
      routing_strategy: enumValue("EFFECTIVE_COST", "RoutingStrategy"),
      weight: number(100),
      cost_model: json({}),
      mismatch_policy: json({}),
      min_amount: number(0),
      status: enumValue("ACTIVE", "RouteStatus"),
      health_state: enumValue("HEALTHY", "HealthState"),
      health_computed_state: enumValue("HEALTHY", "HealthState"),
      scope: json({}),
    }),
  );
  statements.push(
    insert("credential_sets", {
      id: uuid(ids.credentialSetId),
      updated_at: raw("now()"),
      gateway_id: uuid(ids.gatewayId),
      env: enumValue("LIVE", "GatewayEnvironmentType"),
      owner_type: enumValue("PLATFORM", "CredentialOwnerType"),
      settlement_target: enumValue("PLATFORM_CLEARING", "SettlementTarget"),
      entries_ciphertext: json({}),
      status: enumValue("VERIFIED", "CredentialStatus"),
      last_verified_at: raw("now()"),
    }),
  );
  statements.push(
    insert("commission_profiles", {
      id: uuid(ids.commissionProfileId),
      updated_at: raw("now()"),
      rail_code: text(railCode),
      calc_type: enumValue("FLAT", "CommissionCalcType"),
      flat_fee: number(5),
      percentage_rate: number(0),
      min_fee: number(0),
      fee_bearer_default: enumValue("MERCHANT_ABSORBS", "FeeBearer"),
      rounding_mode: text("HALF_UP"),
      effective_from: raw("now() - interval '1 day'"),
      version: number(1),
    }),
  );

  /* link / attempt ------------------------------------------------------- */
  statements.push(
    insert("payment_links", {
      id: uuid(ids.linkId),
      updated_at: raw("now()"),
      key: text(ids.linkKey),
      title: text("Live shadow payment"),
      description: text("A real payment link served by the Rust checkout read path"),
      application_id: uuid(ids.applicationId),
      wallet_id: uuid(ids.walletId),
      amount: number(100),
      currency: text("LYD"),
      fee_bearer: enumValue("MERCHANT_ABSORBS", "FeeBearer"),
      env: enumValue("LIVE", "GatewayEnvironmentType"),
      state: enumValue("PENDING", "PaymentLinkState"),
      expires_at: raw("now() + interval '2 days'"),
    }),
  );
  statements.push(
    insert("attempt_groups", {
      id: uuid(ids.attemptGroupId),
      updated_at: raw("now()"),
      link_id: uuid(ids.linkId),
      customer_fingerprint: text("a".repeat(64)),
    }),
  );
  statements.push(
    insert("payment_attempts", {
      id: uuid(ids.attemptId),
      updated_at: raw("now()"),
      reference: text(ids.attemptReference),
      link_id: uuid(ids.linkId),
      attempt_group_id: uuid(ids.attemptGroupId),
      application_id: uuid(ids.applicationId),
      merchant_id: uuid(ids.merchantId),
      rail_id: uuid(ids.railId),
      route_id: uuid(ids.routeId),
      credential_set_id: uuid(ids.credentialSetId),
      gateway_version_id: uuid(ids.gatewayVersionId),
      commission_profile_id: uuid(ids.commissionProfileId),
      env: enumValue("LIVE", "GatewayEnvironmentType"),
      mode: text("OTP_PULL"),
      status: enumValue("AWAITING_CUSTOMER", "AttemptStatus"),
      requested_amount: number(100),
      total_charged_amount: number(100),
      fee_bearer: enumValue("MERCHANT_ABSORBS", "FeeBearer"),
      currency: text("LYD"),
      wallet_id: uuid(ids.walletId),
      wallet_gl_account_id: uuid(ids.glAccountId),
      customer_fields_masked: json({}),
      context_ciphertext: text(""),
      expires_at: raw("now() + interval '30 minutes'"),
      grace_expires_at: raw("now() + interval '24 hours'"),
    }),
  );

  /* platform settings --------------------------------------------------- */
  const platformSetting = (key: string, value: unknown): string =>
    insert("platform_settings", {
      id: uuid(crypto.randomUUID()),
      updated_at: raw("now()"),
      key: text(key),
      scope: text("PLATFORM"),
      value_json: json(value),
      version: number(1),
      source: text("SEED"),
      effective_from: raw("now() - interval '1 hour'"),
    });

  statements.push(
    platformSetting("communication.email", {
      enabled: true,
      smtpHost: "127.0.0.1",
      smtpPort: 1025,
      smtpSecure: false,
      fromEmail: "noreply@live-shadow.test",
      // No username means no smtpPassword is required; the merchant login gate only needs a
      // configured sender, not a working SMTP server.
      smtpUsername: "",
    }),
  );
  statements.push(
    platformSetting("checkout.support_config", {
      support_phone: "+218910000000",
      support_whatsapp: "+218910000000",
      support_email: "support@live-shadow.test",
      working_hours_en: "09:00-17:00",
      working_hours_ar: "09:00-17:00",
      faq_items: [],
      show_platform_contact: true,
      show_merchant_contact: true,
    }),
  );

  const expect: FixtureExpectations = {
    staffUsers: 1,
    merchantUsers: 1,
    merchants: 1,
    wallets: 1,
    glShards: 1,
    applications: 1,
    accessTokens: 1,
    gateways: 1,
    gatewayVersions: 1,
    rails: 1,
    railRoutes: 1,
    credentialSets: 1,
    commissionProfiles: 1,
    paymentLinks: 1,
    attemptGroups: 1,
    paymentAttempts: 1,
    platformSettings: 2,
  };

  return { ids, secrets, statements, expect };
};

/* ---------------------------------------------------------------- db mapping */

export const fixtureIdColumns: Record<keyof FixtureExpectations, string> = {
  staffUsers: "users WHERE role = 'COMPLIANCE' AND merchant_id IS NULL",
  merchantUsers: "users WHERE role = 'MERCHANT_ADMIN'",
  merchants: "merchants",
  wallets: "wallets",
  glShards: "gl_account_shards",
  applications: "applications",
  accessTokens: "access_tokens",
  gateways: "gateways",
  gatewayVersions: "gateway_versions",
  rails: "rails",
  railRoutes: "rail_routes",
  credentialSets: "credential_sets",
  commissionProfiles: "commission_profiles",
  paymentLinks: "payment_links",
  attemptGroups: "attempt_groups",
  paymentAttempts: "payment_attempts",
  platformSettings: "platform_settings",
};
