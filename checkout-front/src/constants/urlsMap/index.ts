import { getBaseUrl } from "../baseUrl";

// Streams are opened with EventSource, which does NOT go through the axios baseURL,
// so the status stream path must be absolute under the API base.
export const urlsMap = {
    payLink: (linkKey: string) => `v1/pay/${encodeURIComponent(linkKey)}`,
    payInitiate: (linkKey: string) => `v1/pay/${encodeURIComponent(linkKey)}/initiate`,
    payLogs: (linkKey: string, attemptId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}`,
    payStatusStream: (linkKey: string, attemptId: string) =>
        `${getBaseUrl()}/v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}/status`,
    payConfirm: (linkKey: string, attemptId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}/confirm`,
    payResend: (linkKey: string, attemptId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}/resend`,
    payCancel: (linkKey: string, attemptId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}/cancel`,
    payClientEvent: (linkKey: string, attemptId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}/client-event`,
    sandboxAccounts: (linkKey: string, railCode?: string | null) =>
        `v1/pay/${encodeURIComponent(linkKey)}/sandbox-accounts${railCode ? `?railCode=${encodeURIComponent(railCode)}` : ""}`,
    sandboxAccount: (linkKey: string, accountId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/sandbox-accounts/${encodeURIComponent(accountId)}`,
    sandboxAccountMovements: (linkKey: string, accountId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/sandbox-accounts/${encodeURIComponent(accountId)}/movements`,
    sandboxInspector: (linkKey: string, attemptId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}/sandbox-inspector`,
    sandboxSimulate: (linkKey: string, attemptId: string) =>
        `v1/pay/${encodeURIComponent(linkKey)}/logs/${encodeURIComponent(attemptId)}/sandbox-simulate`,
} as const;

export type UrlsMap = typeof urlsMap;
