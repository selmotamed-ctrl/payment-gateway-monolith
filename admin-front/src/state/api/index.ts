import { getBaseUrl } from "@/constants/baseUrl";
import axios from "axios";
import { logout, user } from "../user";
import { sessionHeaders } from "@/utils/security/sessionToken";
import { extractApiError, isAppSuspendedError } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import router from "@/router";
import { sandboxMirrorPath } from "@/state/sandbox";

export const api = axios.create({
    baseURL: getBaseUrl(),
    timeout: 120e3,
    adapter: "fetch",
});

api.interceptors.request.use((config) => {
    for (const [name, value] of Object.entries(sessionHeaders(user.value?.token))) {
        config.headers[name] = value;
    }
    config.headers["X-Client-Channel"] = "admin";
    if (config.url) config.url = sandboxMirrorPath(config.url);
    return config;
});

/** True for calls served by the isolated Sandbox core (Studio controls and the Live mirror). */
export const isSandboxPlaneUrl = (url: string): boolean => /(^|\/)v1\/admin\/sandbox\//.test(url);

let liveSessionCheck: Promise<boolean> | null = null;

/**
 * A 401 from the Sandbox core does not prove the Live session ended: the Sandbox plane has its own
 * database and can refuse a session the Live core still accepts. Ask the Live core once (shared by
 * every concurrent failure) before deciding to sign the user out. Only an explicit Live 401 counts
 * as an expired session; a network error keeps the user signed in.
 */
export const liveSessionStillValid = (token: string): Promise<boolean> => {
    liveSessionCheck ??= fetch(`${getBaseUrl()}/v1/admin/auth/me`, {
        method: "GET",
        credentials: "same-origin",
        headers: { ...sessionHeaders(token), "X-Client-Channel": "admin" },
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

let expireRequested = false;

const expireSession = (): void => {
    // Several page-level requests can fail with 401 in the same tick. Clear the session once.
    if (expireRequested) return;
    expireRequested = true;
    const redirect = router.currentRoute.value.fullPath;
    showSnackBar({
        type: "warning",
        message: "Your session expired. Please sign in again.",
    });
    void logout({ redirect }).finally(() => {
        expireRequested = false;
    });
};

let sandboxWarningShown = false;

api.interceptors.response.use(undefined, async (error) => {
    const extractedError = extractApiError(error);
    if (extractedError) {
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
            void logout();
        }
    }
    throw error;
});
