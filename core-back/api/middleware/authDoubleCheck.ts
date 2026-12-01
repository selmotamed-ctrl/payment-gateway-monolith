import { createHash } from "node:crypto";
import type { NextFunction, Request, Response } from "express";
import * as ipaddr from "ipaddr.js";
import { client } from "../../prisma/client";
import { ApiError } from "../../lib/error";
import { hashAccessToken, verifySessionToken, type SessionChannel } from "../../lib/auth";
import { getExecutionPlane, isSandboxPlane, tokenMatchesPlane } from "../../lib/executionPlane";
import { isSessionRevoked, revokeSession } from "../../lib/auth/revocation";

export type PrincipalKind = "session" | "apiToken";

export interface Principal {
  kind: PrincipalKind;
  userId: string | null;
  role: string | null;
  merchantId: string | null;
  applicationId: string | null;
  authorities: string[];
  scopes: string[];
  tokenId: string | null;
  sessionId: string | null;
  /** Session id (`jti`) and expiry, the handle for server-side revocation. */
  sessionJti?: string | null;
  sessionExp?: number | null;
  /** Channel the session token was minted for (JWT audience). */
  sessionChannel?: SessionChannel | null;
  /**
   * The applications a merchant user is restricted to (`users.app_scope_ids`), read from the user
   * row on every request so a change takes effect without a new login. Empty or absent means the
   * user is not scoped and sees the whole merchant. API tokens are bound by `applicationId` instead.
   */
  appScopeIds?: string[];
  /**
   * S-SEC-04: whether this login completed the second factor (`claims.mfa`). Optional so existing
   * principal literals in tests keep compiling; every real resolver sets it.
   */
  mfa?: boolean;
  /**
   * S-SEC-04: whether the user row requires MFA (`users.mfa_required`). With `mfa !== true`, staff
   * routes and merchant-sensitive routes answer `403 MFA_REQUIRED`.
   */
  mfaRequired?: boolean;
}

declare global {
  namespace Express {
    interface Request {
      principal?: Principal;
      /** S-SEC-05: the verified mTLS CN of the edge that forwarded this request. */
      edgeCn?: string;
    }
  }
}

export const parseAuthorities = (value: unknown): string[] => {
  if (Array.isArray(value)) {
    return value.map((entry) => String(entry)).filter((entry) => entry.length > 0);
  }
  if (value && typeof value === "object") {
    return Object.entries(value as Record<string, unknown>)
      .filter(([, enabled]) => enabled === true)
      .map(([authority]) => authority);
  }
  return [];
};

export const ipWithinCidr = (address: string, cidr: string): boolean => {
  try {
    const parsedAddress = ipaddr.parse(address);
    const [network, prefix] = cidr.split("/");
    if (!network) {
      return false;
    }
    const parsedNetwork = ipaddr.parse(network);
    const prefixLength = prefix === undefined ? parsedAddress.kind() === "ipv4" ? 32 : 128 : Number(prefix);
    if (parsedAddress.kind() !== parsedNetwork.kind()) {
      return false;
    }
    return parsedAddress.match(parsedNetwork, prefixLength);
  } catch {
    return false;
  }
};

export const ipAllowed = (address: string | null, cidrList: readonly string[]): boolean => {
  if (cidrList.length === 0) {
    return true;
  }
  if (!address) {
    return false;
  }
  return cidrList.some((cidr) => ipWithinCidr(address, cidr));
};

const bearerToken = (request: Request): string | null => {
  const header = request.headers.authorization;
  if (typeof header !== "string") {
    return null;
  }
  const match = header.match(/^Bearer\s+(.+)$/i);
  return match ? match[1]?.trim() ?? null : null;
};

export const clientIp = (request: Request): string | null => {
  const forwarded = request.headers["x-real-client-ip"];
  if (typeof forwarded === "string" && forwarded.length > 0) {
    return forwarded;
  }
  return request.ip ?? request.socket.remoteAddress ?? null;
};

const resolveApiTokenPrincipal = async (token: string, request: Request): Promise<Principal> => {
  const tokenHash = hashAccessToken(token);
  const record = await client.accessToken.findUnique({
    where: { tokenHash },
    include: { ips: true },
  });
  if (!record) {
    throw new ApiError(401, "ACCESS_TOKEN_INVALID", "The supplied access token is not recognised");
  }
  if (record.env && record.env !== getExecutionPlane()) {
    throw new ApiError(
      401,
      getExecutionPlane() === "LIVE" ? "SANDBOX_TOKEN_ON_LIVE_PLANE" : "LIVE_TOKEN_ON_SANDBOX_PLANE",
      "The access token belongs to the other execution plane",
    );
  }
  if (record.revokedAt) {
    throw new ApiError(401, "ACCESS_TOKEN_REVOKED", "The supplied access token has been revoked");
  }
  const scopes = parseAuthorities(record.scopes);
  if (record.ipWhitelistEnabled) {
    const cidrs = record.ips.map((entry) => entry.cidr);
    if (!ipAllowed(clientIp(request), cidrs)) {
      throw new ApiError(403, "ACCESS_TOKEN_IP_NOT_ALLOWED", "The request origin is not allowed for this access token");
    }
  }
  if (record.expiresAt && record.expiresAt.getTime() <= Date.now()) {
    throw new ApiError(401, "ACCESS_TOKEN_EXPIRED", "The supplied access token has expired");
  }
  if (record.merchantId) {
    // A suspended or closed merchant must not keep reading or writing through an API token.
    const merchant = await client.merchant.findUnique({
      where: { id: record.merchantId },
      select: { status: true },
    });
    if (!merchant) {
      throw new ApiError(401, "ACCESS_TOKEN_INVALID", "The token's merchant no longer exists");
    }
    if (merchant.status !== "ACTIVE") {
      throw new ApiError(403, "MERCHANT_NOT_ACTIVE", "The merchant is not active", { status: merchant.status });
    }
  }
  await client.accessToken.update({
    where: { id: record.id },
    data: { lastUsedAt: new Date() },
  });
  return {
    kind: "apiToken",
    userId: null,
    role: "MERCHANT_API",
    merchantId: record.merchantId,
    applicationId: record.applicationId,
    authorities: scopes,
    scopes,
    tokenId: record.id,
    sessionId: null,
    // API tokens have no interactive second factor and cannot reach staff or token-management
    // routes (only `/external/*` accepts them).
    mfa: false,
    mfaRequired: false,
  };
};

/**
 * v38: a merchant signs in once, on the Live plane, and the Sandbox plane is
 * a separate database with no copy of that user. The Sandbox process accepts
 * the same signed session (the KMS master key is shared by the deployment) and
 * mirrors the merchant envelope and user into its own database on first use.
 * Authorities come from the SIGNED token claims, never from a header.
 */
interface MirrorUserRecord {
  id: string;
  status: string;
  role: string;
  merchantId: string | null;
  authoritiesMap: unknown;
  appScopeIds: unknown;
  updatedAt: Date;
}

const MIRROR_CHECKER_ROLES = new Set(["SECURITY_ADMIN", "FINANCE", "MLRO", "COMPLIANCE"]);

export interface SandboxMirrorClaims {
  role: string;
  merchantId: string | null;
  authorities: string[];
  appScopeIds: string[];
  issuedAt?: number | null;
}

export interface SandboxMirrorSnapshot {
  status: string;
  role: string;
  merchantId: string | null;
  authoritiesMap: unknown;
  appScopeIds: unknown;
  updatedAt: Date;
}

/**
 * A mirror row is refreshed only from a token issued after the row was last
 * written, and only while the local row is active. This lets a new login apply
 * changed authorities without allowing an older token to overwrite a newer
 * mirror (for example the stale token that exposed this bug).
 */
export const shouldRefreshSandboxMirror = (
  existing: SandboxMirrorSnapshot,
  claims: SandboxMirrorClaims,
): boolean => {
  const issuedAtMs = typeof claims.issuedAt === "number" ? claims.issuedAt * 1000 : 0;
  if (issuedAtMs <= existing.updatedAt.getTime()) return false;
  if (existing.status !== "ACTIVE") return false;
  const authorities = parseAuthorities(existing.authoritiesMap);
  const appScopeIds = Array.isArray(existing.appScopeIds) ? existing.appScopeIds.map(String) : [];
  const sameAuthorities = authorities.length === claims.authorities.length
    && authorities.every((authority, index) => authority === claims.authorities[index]);
  const sameScopes = appScopeIds.length === claims.appScopeIds.length
    && appScopeIds.every((scope, index) => scope === claims.appScopeIds[index]);
  return existing.role !== claims.role
    || existing.merchantId !== claims.merchantId
    || !sameAuthorities
    || !sameScopes;
};

/**
 * The Sandbox plane is a separate database, so it keeps a local mirror of the
 * staff/merchant identity. The first Sandbox request creates the mirror from the
 * signed session claims; later requests must refresh it when the user signs in
 * again with a newer token. Without this refresh a mirror created from a token
 * issued before an authority change keeps the old authorities forever, even
 * though the Live core re-reads its user table.
 *
 * Only a token issued after the mirror row's `updatedAt` may replace the local
 * values. A stale token therefore cannot downgrade a mirror that was already
 * refreshed from a newer login.
 */
const ensureSandboxMirrorUser = async (claims: {
  sub: string;
  role: string;
  merchantId: string | null;
  authorities: string[];
  appScopeIds: string[];
  issuedAt?: number | null;
}): Promise<MirrorUserRecord | null> => {
  if (!isSandboxPlane()) return null;
  const existing = await client.user.findUnique({ where: { id: claims.sub } });
  if (existing) {
    if (!shouldRefreshSandboxMirror(existing, claims)) return existing as MirrorUserRecord;
    const updated = await client.user.update({
      where: { id: existing.id },
      data: {
        role: claims.role as never,
        merchantId: claims.merchantId,
        authoritiesMap: claims.authorities as never,
        appScopeIds: claims.appScopeIds as never,
        isMaker: true,
        isChecker: MIRROR_CHECKER_ROLES.has(claims.role),
      } as never,
    });
    return updated as MirrorUserRecord;
  }
  return client.$transaction(async (tx) => {
    if (claims.merchantId) {
      const merchant = await tx.merchant.findUnique({ where: { id: claims.merchantId } });
      if (!merchant) {
        await tx.merchant.create({
          data: {
            id: claims.merchantId,
            legalName: `Sandbox Merchant ${claims.merchantId.slice(0, 8)}`,
            tradeName: `Sandbox Merchant ${claims.merchantId.slice(0, 8)}`,
            onboardingChannel: "SANDBOX",
            country: "LY",
            status: "ACTIVE",
            kybStatus: "VERIFIED",
            contactEmail: `sandbox+${claims.merchantId}@sandbox.local`,
          } as never,
        });
      }
    }
    return (await tx.user.create({
      data: {
        id: claims.sub,
        email: `sandbox+${claims.sub}@sandbox.local`,
        role: claims.role as never,
        merchantId: claims.merchantId,
        authoritiesMap: claims.authorities as never,
        appScopeIds: claims.appScopeIds as never,
        isMaker: true,
        isChecker: MIRROR_CHECKER_ROLES.has(claims.role),
        mfaRequired: false,
        status: "ACTIVE",
      } as never,
    })) as MirrorUserRecord;
  });
};

const resolveSessionPrincipal = async (token: string): Promise<Principal> => {
  let claims;
  try {
    claims = verifySessionToken(token);
  } catch {
    throw new ApiError(401, "SESSION_INVALID", "The session token is invalid or expired");
  }
  if (await isSessionRevoked(claims.jti)) {
    throw new ApiError(401, "SESSION_REVOKED", "The session has been revoked");
  }
  const user = isSandboxPlane()
    ? await ensureSandboxMirrorUser(claims)
    : await client.user.findUnique({ where: { id: claims.sub } });
  if (!user) {
    throw new ApiError(401, "SESSION_USER_MISSING", "The session principal no longer exists");
  }
  if (user.status !== "ACTIVE") {
    throw new ApiError(403, "SESSION_USER_INACTIVE", "The session principal is not active");
  }
  const invalidBefore = (user as { sessionsInvalidBefore?: Date | null }).sessionsInvalidBefore;
  if (
    invalidBefore &&
    typeof claims.issuedAt === "number" &&
    claims.issuedAt * 1000 < new Date(invalidBefore).getTime()
  ) {
    throw new ApiError(401, "SESSION_REVOKED", "The session was invalidated by a security action");
  }
  const authorities = parseAuthorities(user.authoritiesMap);
  if (authorities.length === 0) {
    throw new ApiError(403, "SESSION_AUTHORITIES_EMPTY", "The session principal has no granted authorities");
  }
  return {
    kind: "session",
    userId: user.id,
    role: user.role,
    merchantId: user.merchantId,
    applicationId: null,
    authorities,
    scopes: authorities,
    tokenId: null,
    sessionId: claims.sub,
    sessionJti: claims.jti,
    sessionExp: claims.exp,
    sessionChannel: claims.channel,
    appScopeIds: Array.isArray(user.appScopeIds) ? user.appScopeIds.map(String) : [],
    // S-SEC-04: `resolveSessionPrincipal` now carries the MFA state; the route guard decides.
    mfa: claims.mfa === true,
    mfaRequired: (user as { mfaRequired?: boolean | null }).mfaRequired === true,
  };
};

export const authenticate = async (request: Request): Promise<Principal> => {
  const token = bearerToken(request);
  if (!token) {
    throw new ApiError(401, "AUTH_REQUIRED", "A bearer token is required for this endpoint");
  }
  if (token.startsWith("pg_live_") || token.startsWith("pg_test_")) {
    const plane = getExecutionPlane();
    if (!tokenMatchesPlane(token, plane)) {
      throw new ApiError(
        401,
        plane === "LIVE" ? "SANDBOX_TOKEN_ON_LIVE_PLANE" : "LIVE_TOKEN_ON_SANDBOX_PLANE",
        plane === "LIVE"
          ? "A sandbox (pg_test_) token cannot be used on the LIVE execution plane"
          : "A live (pg_live_) token cannot be used on the SANDBOX execution plane",
      );
    }
    const principal = await resolveApiTokenPrincipal(token, request);
    return principal;
  }
  return resolveSessionPrincipal(token);
};

export const requireAuthentication = async (
  request: Request,
  _response: Response,
  next: NextFunction,
): Promise<void> => {
  try {
    if (!request.principal) {
      request.principal = await authenticate(request);
    }
    next();
  } catch (error) {
    next(error);
  }
};

export const principalOf = (request: Request): Principal => {
  const principal = request.principal;
  if (!principal) {
    throw new ApiError(401, "AUTH_REQUIRED", "A bearer token is required for this endpoint");
  }
  return principal;
};

/** Platform staff: a session principal that is not bound to a merchant and holds a staff role. */
export const isStaffPrincipal = (principal: Principal): boolean =>
  principal.kind === "session"
  && principal.merchantId === null
  && typeof principal.role === "string"
  && !principal.role.startsWith("MERCHANT_");

/** A merchant user session, or a merchant API token. */
export const isMerchantPrincipal = (principal: Principal): boolean =>
  principal.merchantId !== null
  && (principal.kind === "apiToken"
    || (typeof principal.role === "string" && principal.role.startsWith("MERCHANT_")));

/**
 * S-SEC-02: a principal that claims the merchant channel but may carry no `merchantId`.
 * `isMerchantPrincipal` requires the id, so an unbound merchant session/token would otherwise be
 * classified as "not merchant" and answered with the wrong error.
 */
export const isMerchantShapedPrincipal = (principal: Principal): boolean =>
  principal.kind === "apiToken"
  || principal.merchantId !== null
  || (typeof principal.role === "string" && principal.role.startsWith("MERCHANT_"));

/** Admin channel guard: refuses merchant users and API tokens even when their authority strings overlap. */
export const requireStaffPrincipal = (request: Request, _response: Response, next: NextFunction): void => {
  try {
    const principal = principalOf(request);
    if (!isStaffPrincipal(principal)) {
      throw new ApiError(403, "STAFF_PRINCIPAL_REQUIRED", "This channel is reserved for platform staff");
    }
    if (principal.kind === "session" && principal.sessionChannel !== "admin") {
      throw new ApiError(401, "SESSION_AUDIENCE_INVALID", "The session token was not issued for the admin channel");
    }
    next();
  } catch (error) {
    next(error);
  }
};

/** Merchant channel guard: refuses staff principals. */
export const requireMerchantPrincipal = (request: Request, _response: Response, next: NextFunction): void => {
  try {
    const principal = principalOf(request);
    if (!isMerchantPrincipal(principal)) {
      // S-SEC-02: fail closed with the scope code when the principal is merchant-shaped but has
      // no merchant binding, instead of reporting it as "not a merchant principal".
      if (isMerchantShapedPrincipal(principal)) {
        throw new ApiError(403, "MERCHANT_SCOPE_REQUIRED", "A merchant principal must be bound to a merchant");
      }
      throw new ApiError(403, "MERCHANT_PRINCIPAL_REQUIRED", "This channel is reserved for merchant principals");
    }
    if (principal.kind === "session" && principal.sessionChannel !== "merchant") {
      throw new ApiError(401, "SESSION_AUDIENCE_INVALID", "The session token was not issued for the merchant channel");
    }
    next();
  } catch (error) {
    next(error);
  }
};

export const requireAuthorities = (request: Request, required: readonly string[]): Principal => {
  const principal = principalOf(request);
  if (required.length === 0) {
    return principal;
  }
  const granted = new Set(principal.authorities);
  // The wildcard is a staff-only grant. A merchant user or API token never
  // satisfies a requirement through "*", whatever its authorities map says.
  const wildcard = granted.has("*") && isStaffPrincipal(principal);
  const allowed = required.some((authority) => granted.has(authority) || wildcard);
  if (!allowed) {
    throw new ApiError(403, "AUTHORITY_REQUIRED", "The principal lacks the required authority", {
      required,
    });
  }
  return principal;
};

export const requireMerchantScope = (request: Request, merchantId: string | null | undefined): Principal => {
  const principal = principalOf(request);
  // S-SEC-02: a merchant principal must carry its merchant binding even when the caller passes no
  // resource id. The old helper returned it unchecked, which made every "scope(undefined)" call
  // fail open.
  const shaped = isMerchantShapedPrincipal(principal);
  if (shaped && !principal.merchantId) {
    throw new ApiError(403, "MERCHANT_SCOPE_REQUIRED", "A merchant principal must be bound to a merchant");
  }
  if (!merchantId) {
    return principal;
  }
  if (principal.kind === "apiToken" && principal.merchantId !== merchantId) {
    throw new ApiError(403, "MERCHANT_SCOPE_VIOLATION", "The token is not bound to this merchant");
  }
  if (principal.merchantId && principal.merchantId !== merchantId) {
    throw new ApiError(403, "MERCHANT_SCOPE_VIOLATION", "The principal is not bound to this merchant");
  }
  return principal;
};

/** Merchant route families that require a session which completed MFA (S-SEC-04). */
export const MERCHANT_SENSITIVE_PREFIXES: readonly string[] = [
  "/internal/merchant/cashouts",
  "/internal/merchant/tokens",
  "/internal/merchant/webhooks",
  "/internal/merchant/users",
  "/internal/merchant/onboarding",
];

export const isMerchantSensitivePath = (path: string): boolean =>
  MERCHANT_SENSITIVE_PREFIXES.some(
    (prefix) => path === prefix || path.startsWith(`${prefix}/`),
  );

/**
 * S-SEC-04: refuse a session that says MFA is required but did not complete it.
 *
 * `mfaRequired` comes from `users.mfa_required` and `mfa` from the signed `claims.mfa`; because
 * they are part of the resolved principal, a token minted before the user enabled MFA (or a
 * pre-MFA session) is refused without another database read.
 */
export const requireMfa = (request: Request, _response: Response, next: NextFunction): void => {
  try {
    const principal = principalOf(request);
    if (principal.kind === "apiToken") {
      next();
      return;
    }
    if (principal.mfaRequired === true && principal.mfa !== true) {
      throw new ApiError(
        403,
        "MFA_REQUIRED",
        "This action requires a session that completed multi-factor authentication",
      );
    }
    next();
  } catch (error) {
    next(error);
  }
};

/** Merchant middleware: only the sensitive families are MFA-gated. */
export const requireSensitiveMfa = (request: Request, response: Response, next: NextFunction): void => {
  if (!isMerchantSensitivePath(request.path)) {
    next();
    return;
  }
  requireMfa(request, response, next);
};

export const fingerprint = (parts: readonly (string | null | undefined)[]): string =>
  createHash("sha256").update(parts.filter((part): part is string => Boolean(part)).join("|"), "utf8").digest("hex");

/** Revokes the session that authenticated this request (logout). API tokens are not sessions. */
export const revokePrincipalSession = async (request: Request): Promise<void> => {
  const principal = principalOf(request);
  if (principal.kind !== "session" || !principal.sessionJti) {
    throw new ApiError(400, "NOT_A_SESSION", "Only an interactive session can be logged out");
  }
  await revokeSession(principal.sessionJti, principal.sessionExp ?? Math.floor(Date.now() / 1000) + 12 * 60 * 60);
};
