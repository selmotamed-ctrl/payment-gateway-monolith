import { getBaseUrl } from "@/constants/baseUrl";
import axios from "axios";
import { logout, user } from "../user";
import { sessionHeaders } from "@/utils/security/sessionToken";
import { extractApiError, isAppSuspendedError } from "@/utils/errors/extractor";
import { sandboxMirrorPath } from "@/state/sandbox";
import { showSnackBar } from "@/utils/snackBar";

export const api = axios.create({
    baseURL: getBaseUrl(),
    timeout: 120e3,
    adapter: "fetch",
});

api.interceptors.request.use((config) => {
    for (const [name, value] of Object.entries(sessionHeaders(user.value?.token))) {
        config.headers[name] = value;
    }
    config.headers["X-Client-Channel"] = "merchant";
    if (config.url) config.url = sandboxMirrorPath(config.url);
    return config;
});

/** True for calls served by the isolated Sandbox core (Studio and the Live mirror). */
export const isSandboxPlaneUrl = (url: string): boolean => /(^|\/)v1\/merchant\/sandbox\//.test(url);

let liveSessionCheck: Promise<boolean> | null = null;

/**
 * A 401 from the Sandbox core does not prove the Live session ended (the Sandbox plane has its own
 * database). Ask the Live core once, shared by every concurrent failure; only an explicit Live 401
 * signs the user out, and a network error keeps them signed in.
 */
export const liveSessionStillValid = (token: string): Promise<boolean> => {
    liveSessionCheck ??= fetch(`${getBaseUrl()}/v1/merchant/onboarding/join-request`, {
        method: "GET",
        credentials: "same-origin",
        headers: { ...sessionHeaders(token), "X-Client-Channel": "merchant" },
    })
        .then((response) => response.status !== 401)
        .catch(() => true)
        .finally(() => {
            setTimeout(() => {
                liveSessionCheck = null;
            }, 5_000);
        });
    return liveSessionCheck;
};

let sandboxWarningShown = false;
let expireRequested = false;

const expireSession = (): void => {
    if (expireRequested) return;
    expireRequested = true;
    showSnackBar({ type: "warning", message: "Your session expired. Please sign in again." });
    void logout().finally(() => {
        expireRequested = false;
    });
};

api.interceptors.response.use(undefined, async (error) => {
    const extractedError = extractApiError(error);
    if (extractedError) {
        // A 401 from the credential endpoints is a failed sign-in, not an expired session.
        const url = String(error?.config?.url ?? "");
        const isCredentialRequest = url.includes("/auth/login") || url.includes("/auth/mfa");
        const token = user.value?.token;
        if (extractedError.status == 401 && !isCredentialRequest && token) {
            if (isSandboxPlaneUrl(url) && (await liveSessionStillValid(token))) {
                if (!sandboxWarningShown) {
                    sandboxWarningShown = true;
                    setTimeout(() => {
                        sandboxWarningShown = false;
                    }, 10_000);
                    showSnackBar({
                        type: "warning",
                        message: "The Sandbox could not verify your session. Your Live session is still active.",
                    });
                }
            } else if (user.value?.token === token) {
                expireSession();
            }
        } else if (isAppSuspendedError(extractedError)) {
            expireSession();
        }
    }
    throw error;
});
