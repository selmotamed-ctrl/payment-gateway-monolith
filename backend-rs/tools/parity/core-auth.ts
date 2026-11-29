/**
 * Session tokens for the read matrix and the money journeys.
 *
 * The cores verify an HS256 session signed with a key derived from `KMS_MASTER_KEY`. The harness
 * mints those tokens with the TypeScript core's own `signSession` (dynamic import) so the signing
 * algorithm can never drift from the implementation under test. The Rust core verifies the same
 * derivation; that is itself part of the parity surface.
 *
 * The import needs a complete environment (`lib/env` exits on an invalid one), so the TLS paths and
 * database URL are installed before the import. Tokens are returned to the caller and are never
 * logged or written to a report.
 */

import type { CoreChannelName, CorePki } from "./core-pki";

export interface SessionIdentity {
  userId: string;
  role: string;
  merchantId: string | null;
  appScopeIds: string[];
  authorities: string[];
}

export interface MintContext {
  databaseUrl: string;
  masterKey: string;
  pki: CorePki;
}

let imported: Promise<{
  signSession: (
    claims: {
      sub: string;
      role: string;
      merchantId: string | null;
      authorities: string[];
      appScopeIds: string[];
      mfa: boolean;
      issuedAt?: number | null;
    },
    channel: CoreChannelName,
  ) => string;
}> | undefined;

const loadSigner = async (context: MintContext) => {
  imported ??= (async () => {
    // `lib/env` is a module-level singleton. Install the values it validates before importing it.
    process.env.DATABASE_URL = context.databaseUrl;
    process.env.KMS_MASTER_KEY = context.masterKey;
    process.env.MTLS_CA_CERT_PATH = context.pki.ca;
    process.env.MTLS_SERVER_CERT_PATH = context.pki.serverCert;
    process.env.MTLS_SERVER_KEY_PATH = context.pki.serverKey;
    process.env.OBJECT_STORAGE_KEK_KEYRING ??= `v1:${"ab".repeat(32)}`;
    if (!process.env.NODE_ENV || process.env.NODE_ENV === "test") {
      process.env.NODE_ENV = "development";
    }
    const module = await import("../../../core-back/lib/auth/index.ts");
    return { signSession: module.signSession as never };
  })();
  return imported;
};

/** Sign one session for a core channel. `mfa: true` satisfies the central admin authoriser. */
export const mintSessionToken = async (
  context: MintContext,
  identity: SessionIdentity,
  channel: CoreChannelName,
): Promise<string> => {
  const signer = await loadSigner(context);
  return signer.signSession(
    {
      sub: identity.userId,
      role: identity.role,
      merchantId: identity.merchantId,
      authorities: identity.authorities,
      appScopeIds: identity.appScopeIds,
      mfa: true,
      issuedAt: Math.floor(Date.now() / 1000),
    },
    channel,
  );
};
