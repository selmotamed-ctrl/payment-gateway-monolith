import { computed, ref } from "vue";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { parseExecutionPlane, type ExecutionPlane, type ProviderClassOption } from "@pg/ui";
import { providerClassOptions } from "@pg/ui";

export type ProviderPolicyContext = {
    executionPlane: ExecutionPlane;
    deploymentEnvironment: string;
    production: boolean;
    testingServer: boolean;
    testingServerAttested: boolean;
    allowOfficialSandboxOnLive: boolean;
    allowedProviderClasses: Array<{
        providerSource: string;
        providerEnvironment: string;
        badgeKey: string;
    }>;
};

const normalizePolicy = (raw: Record<string, unknown> | null | undefined): ProviderPolicyContext | null => {
    if (!raw) return null;
    const plane = parseExecutionPlane(raw.executionPlane);
    return {
        executionPlane: plane,
        deploymentEnvironment: String(raw.deploymentEnvironment ?? ""),
        production: Boolean(raw.production),
        testingServer: Boolean(raw.testingServer ?? raw.testingServerAttested),
        testingServerAttested: Boolean(raw.testingServerAttested),
        allowOfficialSandboxOnLive: Boolean(raw.allowOfficialSandboxOnLive),
        allowedProviderClasses: Array.isArray(raw.allowedProviderClasses)
            ? (raw.allowedProviderClasses as ProviderPolicyContext["allowedProviderClasses"])
            : [],
    };
};

export const providerPolicy = ref<ProviderPolicyContext | null>(null);
export const providerPolicyLoading = ref(false);
export const providerPolicyError = ref<string | null>(null);
let inflight: Promise<ProviderPolicyContext | null> | null = null;

export const loadProviderPolicy = async (force = false): Promise<ProviderPolicyContext | null> => {
    if (!force && providerPolicy.value) return providerPolicy.value;
    if (!force && inflight) return inflight;
    providerPolicyLoading.value = true;
    providerPolicyError.value = null;
    inflight = (async () => {
        try {
            const response = await api.get(urlsMap.providerPolicy);
            const payload = response.data?.data ?? response.data ?? {};
            providerPolicy.value = normalizePolicy(payload as Record<string, unknown>);
            return providerPolicy.value;
        } catch (error) {
            providerPolicyError.value = error instanceof Error ? error.message : "Provider policy unavailable";
            providerPolicy.value = null;
            return null;
        } finally {
            providerPolicyLoading.value = false;
            inflight = null;
        }
    })();
    return inflight;
};

export const providerPolicyOptions = computed(() => ({
    testingServer: Boolean(providerPolicy.value?.testingServer),
    allowOfficialSandboxOnLive: Boolean(providerPolicy.value?.allowOfficialSandboxOnLive),
}));

/// Allowed provider classes for the effective policy context, falling back to the local matrix
/// only when the endpoint is unavailable (and never claiming testing-server classes without a
/// server confirmation).
export const effectiveProviderClassOptions = (plane: ExecutionPlane): ProviderClassOption[] => {
    const context = providerPolicy.value;
    if (!context) return providerClassOptions(plane);
    const allowed = context.allowedProviderClasses;
    const local = providerClassOptions(plane, {
        testingServer: context.testingServer,
        allowOfficialSandboxOnLive: context.allowOfficialSandboxOnLive,
    });
    if (allowed.length === 0) return local;
    return local.filter((option) =>
        allowed.some(
            (entry) =>
                entry.providerSource === option.source && entry.providerEnvironment === option.environment,
        ),
    );
};
