import axios from "axios";

function isNetworkError(error: any): boolean {
    return axios.isAxiosError(error) && !error.response;
}

export type ApiError = {
    code: string;
    errors: string[];
    error: string;
    status: number;
};

const networkError: ApiError = {
    error: "network error, please try again!",
    errors: [],
    status: 0,
    code: "network-error",
};

export const UnknownError: ApiError = {
    code: "UNKNOWN",
    error: "unknown error occurred",
    errors: [],
    status: 500,
};

export const extractApiError = (_error: any): ApiError | null => {
    const error: ApiError = _error;
    if (isNetworkError(_error)) {
        return networkError;
    }

    const accumulateSubErrorsList = (error: ApiError) => {
        const errorsList = [] as string[];
        if (Array.isArray(error?.errors)) {
            for (const entry of error.errors) {
                if (typeof entry === "string") errorsList.push(entry);
            }
        } else if (error?.errors && typeof error.errors === "object") {
            const record = error.errors as unknown as Record<string, unknown>;
            for (const key of Object.keys(record)) {
                const entry = record[key];
                if (Array.isArray(entry)) {
                    errorsList.push(...entry);
                }
            }
        }
        return errorsList;
    };

    if (typeof error?.error == "string" && typeof error?.status == "number") {
        return {
            code: error.code,
            error: error.error,
            errors: accumulateSubErrorsList(error),
            status: error.status,
        };
    }

    const response = _error?.response;
    if (!response) {
        return null;
    }

    const httpStatus = typeof response.status === "number" && Number.isFinite(response.status) ? response.status : undefined;
    const responseData = response.data;
    const normalized =
        responseData && typeof responseData === "object" && !Array.isArray(responseData)
            ? (Object.fromEntries(
                  Object.entries(responseData).map(([key, value]) => [String(key).toLowerCase(), value]),
              ) as Record<string, any>)
            : null;

    const rawBodyStatus = normalized?.status;
    const errorStatus =
        typeof rawBodyStatus === "number" && Number.isFinite(rawBodyStatus) ? rawBodyStatus : httpStatus;

    const bodyStringMessage =
        typeof responseData === "string" && responseData.trim() && !responseData.trimStart().startsWith("<")
            ? responseData.trim().slice(0, 300)
            : undefined;
    const errorMessage =
        (typeof normalized?.error === "string" && normalized.error.trim() ? normalized.error : undefined) ??
        (typeof normalized?.message === "string" && normalized.message.trim() ? normalized.message : undefined) ??
        bodyStringMessage ??
        (typeof response.statusText === "string" && response.statusText.trim() ? response.statusText.trim() : undefined) ??
        (typeof _error?.message === "string" && _error.message.trim() ? _error.message.trim() : undefined) ??
        "unexpected error occurred";

    const errorCode =
        typeof normalized?.code === "string" && normalized.code.trim() ? normalized.code : "HTTP_ERROR";

    const errorList = Array.isArray(normalized?.errors)
        ? normalized.errors
        : normalized?.errors && typeof normalized.errors === "object"
          ? accumulateSubErrorsList(normalized as ApiError)
          : [];

    if (typeof errorStatus === "number") {
        return {
            code: errorCode,
            error: errorMessage,
            errors: errorList,
            status: errorStatus,
        };
    }
    return null;
};

export const extractApiErrorMessage = (error: any): string => {
    const extracted = extractApiError(error);
    if (!extracted) {
        return "unexpected error occurred";
    }
    return extracted.error || "unexpected error occurred";
};

export const extractApiErrorDetails = (error: any): string[] => {
    const extracted = extractApiError(error);
    if (!extracted) {
        return [];
    }
    return extracted.errors?.length ? extracted.errors : [];
};

export const isAppSuspendedError = (error: ApiError | null | undefined): boolean => {
    if (!error) {
        return false;
    }
    return ["APP_SUSPENDED", "PLATFORM_SUSPENDED"].includes(String(error.code || "").toUpperCase());
};


export const isAppScopeRestrictedError = (error: unknown): boolean => {
    if (!error || typeof error !== "object") {
        return false;
    }
    const candidate = error as { code?: unknown; response?: { data?: { code?: unknown } } };
    const direct = String(candidate.code ?? "").toUpperCase();
    const response = String(candidate.response?.data?.code ?? "").toUpperCase();
    return direct === "APP_SCOPE_RESTRICTED" || response === "APP_SCOPE_RESTRICTED";
};
