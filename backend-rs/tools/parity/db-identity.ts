/**
 * Development identities created by `create-dev-users` on each side.
 *
 * The two databases have different UUIDs for the same logical user, so every token is minted for
 * its own side. Reports never include the ids or the e-mail addresses.
 */

import { connectSql, parseJsonArray } from "./db-client";
import { maskEmail, redactUrl } from "./redact";

export interface DevIdentity {
  email: string;
  userId: string;
  role: string;
  merchantId: string | null;
  appScopeIds: string[];
  authorities: string[];
  status: string;
}

export const DEV_ADMIN_EMAIL = "dev-admin@payment-gateway.local";
export const DEV_MERCHANT_EMAIL = "dev-merchant@payment-gateway.local";

interface UserRow {
  id: string;
  role: string;
  merchant_id: string | null;
  app_scope_ids: unknown;
  authorities_map: unknown;
  status: string;
}

const toIdentity = (row: UserRow, email: string): DevIdentity => ({
  email,
  userId: String(row.id),
  role: String(row.role),
  merchantId: row.merchant_id ? String(row.merchant_id) : null,
  appScopeIds: parseJsonArray(row.app_scope_ids),
  authorities: parseJsonArray(row.authorities_map),
  status: String(row.status),
});

export const loadDevIdentity = async (
  databaseUrl: string,
  email: string,
): Promise<DevIdentity> => {
  const sql = connectSql(databaseUrl);
  try {
    const rows = await sql.query<UserRow>(
      `SELECT id::text AS id,
              role::text AS role,
              merchant_id::text AS merchant_id,
              app_scope_ids,
              authorities_map,
              status::text AS status
         FROM users
        WHERE lower(email) = lower($1)
        LIMIT 1`,
      [email],
    );
    const row = rows[0];
    if (!row) {
      throw new Error(
        `PARITY_DEV_USER_MISSING: ${maskEmail(email)} is absent from ${redactUrl(databaseUrl)}`,
      );
    }
    return toIdentity(row, email);
  } finally {
    await sql.close();
  }
};

export interface SideIdentities {
  admin: DevIdentity;
  merchant: DevIdentity;
}

export const loadSideIdentities = async (databaseUrl: string): Promise<SideIdentities> => ({
  admin: await loadDevIdentity(databaseUrl, DEV_ADMIN_EMAIL),
  merchant: await loadDevIdentity(databaseUrl, DEV_MERCHANT_EMAIL),
});

/** Non-secret description of a side's identities for the report. */
export const describeIdentities = (identities: SideIdentities): Record<string, unknown> => ({
  admin: {
    email: maskEmail(identities.admin.email),
    role: identities.admin.role,
    status: identities.admin.status,
    authorities: identities.admin.authorities.length,
  },
  merchant: {
    email: maskEmail(identities.merchant.email),
    role: identities.merchant.role,
    status: identities.merchant.status,
    merchantId: identities.merchant.merchantId ? "<uuid>" : null,
    appScopes: identities.merchant.appScopeIds.length,
  },
});
