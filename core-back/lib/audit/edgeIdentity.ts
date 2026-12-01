/**
 * S-SEC-05: audit attribution for a request that reached core through an edge.
 *
 * Core accepts `x-real-client-ip` only because `/internal/*` is mTLS-guarded and
 * the edges overwrite the header; the verified edge CN is recorded next to the
 * address in the audit row so the forwarded value can be traced to the service
 * that supplied it. The legacy `audit_log` table has no address columns, so the
 * identity is only shipped to the dedicated audit database (its `client_ip` and
 * `user_agent` columns); `writeAudit` keeps the compatibility row unchanged.
 */
export interface AuditClientIdentity {
  clientIp: string | null;
  /** `edge=<CN>; <user agent>` when the request came from an edge, else the user agent. */
  userAgent: string | null;
}

export const auditClientIdentity = (input: {
  clientIp?: string | null;
  userAgent?: string | null;
  edgeCn?: string | null;
}): AuditClientIdentity => {
  const ip = typeof input.clientIp === "string" ? input.clientIp.trim() : "";
  const userAgent = typeof input.userAgent === "string" ? input.userAgent.trim() : "";
  const edgeCn = typeof input.edgeCn === "string" ? input.edgeCn.trim() : "";
  const decorated = edgeCn
    ? `edge=${edgeCn}${userAgent ? `; ${userAgent}` : ""}`
    : userAgent;
  return {
    clientIp: ip ? ip.slice(0, 45) : null,
    userAgent: decorated ? decorated.slice(0, 512) : null,
  };
};
