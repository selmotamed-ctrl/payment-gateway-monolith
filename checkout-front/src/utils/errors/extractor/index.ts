import axios from "axios";

function isNetworkError(error: any): boolean {
    return axios.isAxiosError(error) && !error.response;
}

export type ApiError = {
    code: string;
    errors: string[];
    error: string;
    status: number;
    details?: Record<string, unknown> | unknown[] | null;
    reference?: string | null;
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
        for (const key in error?.errors) {
            errorsList.push(...((error.errors as any)[key] || []));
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

    const responseStatus = typeof _error?.response?.status === "number" ? _error.response.status : undefined;

    if (!_error?.response?.data || typeof _error?.response?.data != "object") {
        if (responseStatus !== undefined) {
            return {
                code: "UNKNOWN",
                error: "",
                errors: [],
                status: responseStatus,
            };
        }
        return null;
    }

    const errorData: ApiError = _error.response?.data;

    const normalized = Object.fromEntries(
        Object.entries(errorData).map(([key, value]) => {
            return [String(key).toLowerCase(), value];
        }),
    ) as any;

    const errorStatus: number | undefined = typeof normalized?.status === "number" ? normalized.status : responseStatus;
    const errorMessage: string =
        typeof normalized?.error === "string"
            ? normalized.error
            : typeof normalized?.message === "string"
                ? normalized.message
                : "";
    const errorCode: string = typeof normalized?.code === "string" && normalized.code ? normalized.code : "UNKNOWN";
    const details =
        normalized?.details && typeof normalized.details === "object"
            ? (normalized.details as Record<string, unknown> | unknown[])
            : null;
    const reference = typeof normalized?.reference === "string" && normalized.reference ? normalized.reference : null;

    if (typeof errorStatus === "number") {
        return {
            code: errorCode,
            error: errorMessage,
            errors: Array.isArray(normalized.errors) ? normalized.errors : [],
            status: errorStatus,
            details,
            reference,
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
