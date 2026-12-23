import fs from "node:fs";
import path from "node:path";

export type Identity = "verifier" | "datalab" | "operator" | "caseBOwner";

export interface IdentityEntry {
  identity: Identity;
  emailEnv: string;
  defaultEmail: string;
  passwordKey: string;
  credentialFile: string;
  loginEdge: "admin" | "merchant";
}

export const IDENTITY_TABLE: Record<Identity, IdentityEntry> = {
  verifier: {
    identity: "verifier",
    emailEnv: "UAT_VERIFIER_EMAIL",
    defaultEmail: "uat.verifier@pg.dev",
    passwordKey: "UAT_VERIFIER_PASSWORD",
    credentialFile: "uat_verifier_password",
    loginEdge: "admin",
  },
  datalab: {
    identity: "datalab",
    emailEnv: "UAT_DATA_LAB_EMAIL",
    defaultEmail: "uat.datalab@pg.dev",
    passwordKey: "UAT_DATA_LAB_PASSWORD",
    credentialFile: "uat_data_lab_password",
    loginEdge: "admin",
  },
  operator: {
    identity: "operator",
    emailEnv: "UAT_OPERATOR_EMAIL",
    defaultEmail: "uat.operator@pg.dev",
    passwordKey: "UAT_OPERATOR_PASSWORD",
    credentialFile: "uat_operator_password",
    loginEdge: "admin",
  },
  caseBOwner: {
    identity: "caseBOwner",
    emailEnv: "UAT_CASE_B_OWNER_EMAIL",
    defaultEmail: "uat.caseb.owner@uat.local",
    passwordKey: "UAT_CASE_B_OWNER_PASSWORD",
    credentialFile: "uat_case_b_owner_password",
    loginEdge: "merchant",
  },
};

export const FIXED_IDENTITIES: readonly Identity[] = [
  "verifier",
  "datalab",
  "operator",
  "caseBOwner",
];

export function isIdentity(value: unknown): value is Identity {
  return (
    value === "verifier" ||
    value === "datalab" ||
    value === "operator" ||
    value === "caseBOwner"
  );
}

export function identityEntry(identity: Identity): IdentityEntry {
  return IDENTITY_TABLE[identity];
}

export function identityEmail(identity: Identity): string {
  const entry = IDENTITY_TABLE[identity];
  const value = process.env[entry.emailEnv];
  if (typeof value === "string" && value.trim().length > 0) return value.trim();
  return entry.defaultEmail;
}

function stripOneTrailingNewline(value: string): string {
  if (value.endsWith("\r\n")) return value.slice(0, -2);
  if (value.endsWith("\n")) return value.slice(0, -1);
  return value;
}

/**
 * Resolve a systemd credential or environment secret. Never log or return it to an HTTP client.
 * Order: `$CREDENTIALS_DIRECTORY/<NAME>` (when set and readable), then `process.env[NAME]`; an
 * absolute env value pointing at an existing file is read as a file, otherwise the value itself
 * is the secret. Exactly one trailing `\n` or `\r\n` is trimmed.
 */
export function readSecret(name: string): string | null {
  if (typeof name !== "string" || !/^[A-Z][A-Z0-9_]*$/.test(name)) return null;

  const dir = process.env.CREDENTIALS_DIRECTORY;
  if (typeof dir === "string" && dir.trim().length > 0) {
    const credentialPath = path.join(dir, name);
    try {
      if (fs.statSync(credentialPath).isFile()) {
        const raw = fs.readFileSync(credentialPath, "utf8");
        const value = stripOneTrailingNewline(raw);
        if (value.length > 0) return value;
      }
    } catch {
      // Unreadable or absent credential file: fall back to the environment.
    }
  }

  const envValue = process.env[name];
  if (typeof envValue !== "string" || envValue.length === 0) return null;

  if (path.isAbsolute(envValue)) {
    try {
      if (fs.statSync(envValue).isFile()) {
        const raw = fs.readFileSync(envValue, "utf8");
        const value = stripOneTrailingNewline(raw);
        return value.length > 0 ? value : null;
      }
    } catch {
      return null;
    }
  }

  const value = stripOneTrailingNewline(envValue);
  return value.length > 0 ? value : null;
}

const API_DEFAULTS = {
  admin: "http://127.0.0.1:4101",
  merchant: "http://127.0.0.1:4102",
  checkout: "http://127.0.0.1:4103",
} as const;

const API_ENV = {
  admin: "UAT_ADMIN_API",
  merchant: "UAT_MERCHANT_API",
  checkout: "UAT_CHECKOUT_API",
} as const;

export type ApiPlane = keyof typeof API_DEFAULTS;

function trimTrailingSlash(value: string): string {
  return value.replace(/\/+$/, "");
}

export function apiBase(plane: ApiPlane): string {
  const envValue = process.env[API_ENV[plane]];
  const trimmed = typeof envValue === "string" ? envValue.trim() : "";
  return trimTrailingSlash(trimmed || API_DEFAULTS[plane]);
}

const PORTAL_DEFAULTS = {
  admin: "http://127.0.0.1:8080",
  merchant: "http://127.0.0.1:8085",
  checkout: "http://127.0.0.1:8083",
  fakeRails: "https://127.0.0.1:8447",
} as const;

const PORTAL_ENV = {
  admin: "UAT_ADMIN_PORTAL_URL",
  merchant: "UAT_MERCHANT_PORTAL_URL",
  checkout: "UAT_CHECKOUT_PORTAL_URL",
  fakeRails: "UAT_FAKE_RAILS_PORTAL_URL",
} as const;

export type PortalKind = keyof typeof PORTAL_DEFAULTS;

export function portalBase(kind: PortalKind): string {
  const envValue = process.env[PORTAL_ENV[kind]];
  const trimmed = typeof envValue === "string" ? envValue.trim() : "";
  return trimTrailingSlash(trimmed || PORTAL_DEFAULTS[kind]);
}

export function publicCheckoutUrl(): string {
  const envValue = process.env.UAT_PUBLIC_CHECKOUT_URL;
  const trimmed = typeof envValue === "string" ? envValue.trim() : "";
  return trimTrailingSlash(trimmed || "http://127.0.0.1:8083");
}

export function labMerchantId(): string {
  const envValue = process.env.UAT_LAB_MERCHANT_ID;
  const trimmed = typeof envValue === "string" ? envValue.trim() : "";
  return trimmed || "0192f6a0-1111-7111-8111-111111111111";
}

export function hostPortOf(baseUrl: string): string {
  try {
    const parsed = new URL(baseUrl);
    return parsed.host || baseUrl;
  } catch {
    return baseUrl.replace(/^[a-z]+:\/\//i, "").split("/")[0] || baseUrl;
  }
}

/**
 * Test assertion helper: throws (without echoing any value) when text contains a live secret,
 * token/JWT shape, or the seed test-token marker.
 */
export function assertNoSecretsInText(text: string): void {
  if (typeof text !== "string") throw new Error("Text must be a string.");
  for (const identity of FIXED_IDENTITIES) {
    const secret = readSecret(IDENTITY_TABLE[identity].passwordKey);
    if (secret !== null && secret.length > 0 && text.includes(secret)) {
      throw new Error("Secret value detected in text.");
    }
  }
  if (/\b(?:sk_(?:live|test)_[A-Za-z0-9]+|pg_(?:live|test|sbx)_[A-Za-z0-9_-]+)\b/.test(text)) {
    throw new Error("Secret-like token detected in text.");
  }
  if (/\bBearer\s+\S+/i.test(text)) {
    throw new Error("Bearer credential detected in text.");
  }
  if (/eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+/.test(text)) {
    throw new Error("JWT-like value detected in text.");
  }
  if (/\btestToken(?:Warning)?\b/.test(text)) {
    throw new Error("Seed test token marker detected in text.");
  }
}
