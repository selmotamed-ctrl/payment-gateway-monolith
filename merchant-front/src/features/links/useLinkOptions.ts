import { computed, watch, type Ref } from "vue";
import { sandboxPath } from "@/api/sandbox";
import { urlsMap } from "@/constants/urlsMap";
import { api } from "@/state/api";
import { useLocale } from "@/utils/vael-compat";

export interface LinkApplication {
    id: string;
    name: string;
    assignedWalletId: string;
    assignedWallet?: { currency?: string };
    walletCurrency?: string;
}

type LinkOptions = { applicationId: string; expiresAt: string; allowedRails: string[] };
type Rail = { value: string; title: string; nameAr?: string };

export function useLinkOptions(form: Ref<LinkOptions>, applications: Ref<LinkApplication[]>, sandbox: boolean) {
    const { t, current } = useLocale();
    const currency = computed(() => {
        const app = applications.value.find(item => item.id === form.value.applicationId);
        return (app?.assignedWallet?.currency ?? app?.walletCurrency ?? "").trim().toUpperCase();
    });
    watch(() => form.value.applicationId, () => { form.value.allowedRails = []; });

    const endpoint = sandbox ? sandboxPath("/options/link-rails") : urlsMap.options("link-rails");
    async function fetchRails(search: string, _page: number, signal: AbortSignal) {
        const { applicationId } = form.value;
        if (!applicationId) return [];
        const response = await api.get(endpoint, { params: { applicationId, search: search || undefined, limit: 100 }, signal });
        const data = response.data?.data ?? response.data;
        return (data.items ?? []).map((rail: Rail) => ({
            value: rail.value,
            title: `${(current.value === "ar" && rail.nameAr) || rail.title} (${rail.value})`,
        }));
    }

    function linkOptions() {
        const { applicationId, expiresAt, allowedRails } = form.value;
        if (!currency.value) throw new Error(t("Select an application with a linked wallet."));
        const expiry = expiresAt ? new Date(expiresAt) : null;
        if (expiry && !(expiry.getTime() > Date.now())) throw new Error(t("Choose a future expiration time."));
        return {
            applicationId, currency: currency.value,
            ...(expiry ? { expiresAt: expiry.toISOString() } : {}),
            ...(allowedRails.length ? { allowedRails } : {}),
        };
    }
    return { currency, fetchRails, linkOptions };
}
