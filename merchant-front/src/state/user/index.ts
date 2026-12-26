import type { UserAuthorityType, UserAuthoritiesMapType } from "@/utils/authorities";
import router from "@/router";
import { nextTick, ref } from "vue";
import { getBaseUrl } from "@/constants/baseUrl";
import { urlsMap } from "@/constants/urlsMap";
import { revokeServerSession, sessionHeaders } from "@/utils/security/sessionToken";
import { mapHasAllAuthorities, mapHasAuthority, type MerchantRole } from "@/utils/authorities";
import { clearOptionsCache } from "@/tables/referenceOptions";

export type MerchantUserInfo = {
    id: string;
    name: string;
    username: string;
    role: MerchantRole | string;
    email: string | null;
    phone: string | null;
    merchantId: string;
    merchantTradeName: string;
    authoritiesMap: UserAuthoritiesMapType;
    appScopeIds: string[];
    isMaker: boolean;
    isChecker: boolean;
};

export type UserState = {
    token: string;
    refreshToken: string | null;
    userInfo: MerchantUserInfo;
};

export const userStorageKey = "PAYMENT_GATEWAY:MERCHANT:USER";

export const setUserState = (userData: UserState | null) => {
    clearOptionsCache();
    user.value = userData;

    if (userData) {
        localStorage.setItem(userStorageKey, JSON.stringify(userData));
    } else {
        localStorage.removeItem(userStorageKey);
    }
};

export const loggingOut = ref(false);

export const logout = async () => {
    loggingOut.value = true;
    clearOptionsCache();
    // Server-side revoke (GAP-019): best effort, the local session is cleared regardless.
    await revokeServerSession(fetch, `${getBaseUrl()}/${urlsMap.authLogout}`, user.value?.token);
    setUserState(null);
    await nextTick();
    await router.push({ name: "Login" }).catch(() => undefined);
    loggingOut.value = false;
};

export const getUserStateFromLocalStorage = (): UserState | null => {
    try {
        const storedData = localStorage.getItem(userStorageKey);
        if (!storedData) {
            return null;
        }
        const parsed = JSON.parse(storedData) as UserState;
        if (!parsed?.token || !parsed?.userInfo) {
            return null;
        }
        return parsed;
    } catch (error) {
        console.error("Error retrieving user info from storage", error);
        localStorage.removeItem(userStorageKey);
        return null;
    }
};

/**
 * Validate the stored session against the Live core before the first protected route renders.
 * A fresh deployment replaces the user table, so an old token must produce one login redirect
 * instead of a burst of 401s from every page request. Network errors keep the session.
 */
let bootSessionValidation: { token: string; promise: Promise<boolean> } | null = null;

export const validateLiveSession = (token: string): Promise<boolean> => {
    if (!token) return Promise.resolve(false);
    if (bootSessionValidation?.token === token) return bootSessionValidation.promise;
    const promise = fetch(`${getBaseUrl()}/v1/merchant/onboarding/join-request`, {
        method: "GET",
        credentials: "same-origin",
        headers: { ...sessionHeaders(token), "X-Client-Channel": "merchant" },
    })
        .then((response) => response.status !== 401)
        .catch(() => true);
    bootSessionValidation = { token, promise };
    return promise;
};

export const user = ref<null | UserState>(getUserStateFromLocalStorage());

export const hasOneOfAuthorities = (required?: UserAuthorityType[] | null): boolean =>
    mapHasAuthority(user.value?.userInfo?.authoritiesMap, required);

export const hasAllAuthorities = (required?: UserAuthorityType[] | null): boolean =>
    mapHasAllAuthorities(user.value?.userInfo?.authoritiesMap, required);

export const isAuthenticated = () => !!user.value?.token && !!user.value?.userInfo;

export const merchantRole = () => String(user.value?.userInfo?.role ?? "");
