import { api } from "@/state/api";
import { sandboxMode } from "@/state/sandbox";
import { user } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import type { FilterOption } from "@pg/ui";

const MAX_CACHE_ENTRIES = 200;
const cache = new Map<string, FilterOption[]>();
let cacheGeneration = 0;

export const clearOptionsCache = (): void => {
    cacheGeneration += 1;
    cache.clear();
};

const optionsCacheKey = (kind: string, search: string): string => {
    const plane = sandboxMode.value ? "sandbox" : "live";
    const merchantId = user.value?.userInfo?.merchantId ?? "anon";
    return `${plane}:${merchantId}:${kind}:${search}`;
};

const setCachedOptions = (key: string, items: FilterOption[]): void => {
    if (cache.has(key)) {
        cache.delete(key);
    } else if (cache.size >= MAX_CACHE_ENTRIES) {
        const oldestKey = cache.keys().next().value;
        if (oldestKey !== undefined) {
            cache.delete(oldestKey);
        }
    }
    cache.set(key, items);
};

export const createOptionsLoader = (kind: string) => async (search: string): Promise<FilterOption[]> => {
    const generation = cacheGeneration;
    const key = optionsCacheKey(kind, search);
    const cached = cache.get(key);
    if (cached) {
        return cached;
    }
    const response = await api.get(urlsMap.options(kind), {
        params: { search: search || undefined, limit: 50 },
    });
    const payload = response.data?.data ?? response.data ?? {};
    const items = (payload.items ?? []) as FilterOption[];
    if (generation === cacheGeneration && key === optionsCacheKey(kind, search)) {
        setCachedOptions(key, items);
    }
    return items;
};
