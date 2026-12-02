import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useRoute } from "vue-router";
import {PgButton} from "@pg/ui";
import {StateView} from "@pg/ui";
import { user, hasOneOfAuthorities } from "@/state/user";
import { api } from "@/state/api";
import { openSseStream } from "@/utils/security/sseFetch";
import { sessionHeaders } from "@/utils/security/sessionToken";
import { urlsMap } from "@/constants/urlsMap";
import { sandboxMirrorAbsolute } from "@/state/sandbox";
import { buildCheckoutUrl } from "@/utils/security/checkoutUrl";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { showConfirm } from "@/utils/confirm";
import QRCode from "qrcode";
import {SurfaceCard, SurfaceCardText} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {DescriptionList, type DescriptionItem} from "@pg/ui";
import {EmptyState} from "@pg/ui";

type ScreenState = {
    screenCode: string;
    merchantName: string;
    linkKey: string | null;
    amount: string | null;
    currency: string | null;
    railCode: string | null;
    status: string | null;
    reference: string | null;
    updatedAt: string | null;
    expiresAt: string | null;
};

/**
 * Cashier cancel. The relative path is mirrored to the Sandbox namespace by the api interceptor.
 */
const posScreenCancelPath = (code: string) => urlsMap.posScreenCancel(code);

/**
 * The countdown is its own tiny component so the one-second tick updates one text node instead of
 * re-rendering the whole cashier screen (and never rebuilds the QR image).
 */
const CountdownText = dc(
    (props: { expiresAt?: string }) => {
        const { t } = useLocale();
        const now = ref(Date.now());
        const timer = window.setInterval(() => {
            if (props.expiresAt) {
                now.value = Date.now();
            }
        }, 1000);
        onBeforeUnmount(() => window.clearInterval(timer));

        const seconds = computed(() => {
            if (!props.expiresAt) {
                return null;
            }
            const timestamp = Date.parse(props.expiresAt);
            if (Number.isNaN(timestamp)) {
                return null;
            }
            return Math.max(0, Math.floor((timestamp - now.value) / 1000));
        });

        const text = computed(() => {
            const value = seconds.value;
            if (value === null) {
                return "—";
            }
            if (value <= 0) {
                return t("Expired");
            }
            const minutes = Math.floor(value / 60);
            const remainder = value % 60;
            return `${String(minutes).padStart(2, "0")}:${String(remainder).padStart(2, "0")}`;
        });

        return () => (
            <span class="pg-mono" dir="ltr" style={{ fontVariantNumeric: "tabular-nums" }}>
                {text.value}
            </span>
        );
    },
    { props: { expiresAt: { type: String, default: "" } } },
);

const PosScreenPage = dc(() => {
    const { t } = useLocale();
    const route = useRoute();
    const state = ref<ScreenState | null>(null);
    const connected = ref(false);
    const error = ref<string | null>(null);
    const loading = ref(true);
    const cancelling = ref(false);

    let source: { close: () => void } | null = null;
    let retryTimer: number | null = null;
    let retries = 0;

    const code = () => String(route.params.code ?? "");

    const blankState = (): ScreenState => ({
        screenCode: code(),
        merchantName: user.value?.userInfo?.merchantTradeName ?? "",
        linkKey: null,
        amount: null,
        currency: null,
        railCode: null,
        status: null,
        reference: null,
        updatedAt: null,
        expiresAt: null,
    });

    const mergeScreen = (screen: Partial<ScreenState>): ScreenState => {
        const base = state.value ?? blankState();
        return {
            screenCode: screen.screenCode ?? base.screenCode,
            merchantName: screen.merchantName ?? base.merchantName,
            linkKey: screen.linkKey !== undefined ? screen.linkKey : base.linkKey,
            amount: screen.amount !== undefined ? screen.amount : base.amount,
            currency: screen.currency !== undefined ? screen.currency : base.currency,
            railCode: screen.railCode !== undefined ? screen.railCode : base.railCode,
            status: screen.status !== undefined ? screen.status : base.status,
            reference: screen.reference !== undefined ? screen.reference : base.reference,
            updatedAt: screen.updatedAt !== undefined ? screen.updatedAt : base.updatedAt,
            expiresAt: screen.expiresAt !== undefined ? screen.expiresAt : base.expiresAt,
        };
    };

    // The 3-second poll repeats the same ten fields; committing only a real change keeps the
    // page (and the QR image) from being rebuilt on every frame.
    const commit = (next: ScreenState) => {
        if (state.value && JSON.stringify(state.value) === JSON.stringify(next)) {
            return;
        }
        state.value = next;
    };

    const applyFrame = (data: string) => {
        try {
            const payload = JSON.parse(data);
            // The backend adds a `screen` frame carrying the live payment context
            // (`linkKey`, `expiresAt`, `railCode`). Older servers only send `attempts`; both must
            // keep the page working, and a missing field is preserved, never thrown.
            if (payload?.screen && typeof payload.screen === "object" && !Array.isArray(payload.screen)) {
                commit(mergeScreen(payload.screen as Partial<ScreenState>));
                error.value = null;
                return;
            }
            // A frame that carries the screen fields at the top level (no wrapper) is accepted
            // too, as long as it is not an attempt row (attempts carry neither key).
            if (
                payload &&
                typeof payload === "object" &&
                !Array.isArray(payload) &&
                ("screenCode" in payload || "linkKey" in payload)
            ) {
                commit(mergeScreen(payload as Partial<ScreenState>));
                error.value = null;
                return;
            }
            // The stream sends `event: attempts` with an array of attempt rows.
            const attempts = Array.isArray(payload)
                ? payload
                : Array.isArray(payload?.attempts)
                    ? payload.attempts
                    : [];
            const latest = attempts[0] ?? null;
            if (!latest) {
                error.value = null;
                return;
            }
            commit(mergeScreen({
                screenCode: code(),
                amount: latest.totalChargedAmount ?? latest.requestedAmount ?? null,
                currency: latest.currency ?? null,
                railCode: latest.railCode ?? null,
                status: latest.status ?? null,
                reference: latest.reference ?? null,
                updatedAt: latest.updatedAt ?? latest.createdAt ?? null,
                expiresAt: latest.expiresAt ?? null,
            }));
            error.value = null;
        } catch {
            error.value = t("Something went wrong");
        }
    };

    // fetch-streaming (not EventSource) so the Authorization header is sent: the stream is authenticated.
    const connect = () => {
        source?.close();
        if (retryTimer !== null) {
            window.clearTimeout(retryTimer);
            retryTimer = null;
        }
        loading.value = state.value === null;
        const token = user.value?.token;
        source = openSseStream({
            url: sandboxMirrorAbsolute(urlsMap.posScreenStream(code())),
            headers: token ? { ...sessionHeaders(token), "X-Client-Channel": "merchant" } : {},
            onOpen: () => {
                connected.value = true;
                loading.value = false;
                retries = 0;
            },
            onFrame: (frame) => applyFrame(frame.data),
            onClose: () => {
                connected.value = false;
                loading.value = false;
                retries += 1;
                if (retries > 8) {
                    error.value = t("Something went wrong");
                    return;
                }
                retryTimer = window.setTimeout(connect, Math.min(30000, 1000 * 2 ** retries));
            },
        });
    };

    const load = async () => {
        error.value = null;
        retries = 0;
        connect();
    };

    void load();

    onBeforeUnmount(() => {
        if (retryTimer !== null) {
            window.clearTimeout(retryTimer);
        }
        source?.close();
        source = null;
    });

    const qrUrl = computed(() => {
        const key = state.value?.linkKey;
        return key
            ? buildCheckoutUrl(key, import.meta.env.VITE_CHECKOUT_BASE_URL, location.origin)
            : "";
    });

    const qrDataUrl = ref<string | null>(null);
    watch(
        qrUrl,
        async (url) => {
            if (!url) {
                qrDataUrl.value = null;
                return;
            }
            try {
                const dataUrl = await QRCode.toDataURL(url, {
                    width: 320,
                    margin: 2,
                    errorCorrectionLevel: "M",
                });
                // A newer link may have arrived while the QR was rendering.
                if (qrUrl.value === url) {
                    qrDataUrl.value = dataUrl;
                }
            } catch {
                // A failed QR render degrades to the link text below.
                qrDataUrl.value = null;
            }
        },
        { immediate: true },
    );

    const canCancel = computed(() => {
        if (!hasOneOfAuthorities(["pos:manage", "pos.manage", "pos.operate", "merchant:write"])) {
            return false;
        }
        if (!state.value?.linkKey) {
            return false;
        }
        return !["CANCELLED", "SUCCEEDED", "FAILED", "EXPIRED"].includes(
            String(state.value.status ?? "").toUpperCase(),
        );
    });

    const cancelPayment = async () => {
        if (!canCancel.value || cancelling.value) {
            return;
        }
        const confirmed = await showConfirm({
            title: t("Cancel this payment?"),
            message: t("The customer's payment link will be cancelled."),
            submitButtonLabel: t("Cancel payment"),
            type: "warning",
        }).catch(() => false);
        if (!confirmed) {
            return;
        }
        cancelling.value = true;
        try {
            await api.post(posScreenCancelPath(code()), {});
            if (state.value) {
                state.value = { ...state.value, status: "CANCELLED" };
            }
            showSnackBar({ type: "success", message: t("Payment cancelled") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            cancelling.value = false;
        }
    };

    const detailItems = (): DescriptionItem[] => [
        {
            label: t("Amount"),
            value: <MoneyDisplay amount={state.value?.amount} currency={state.value?.currency || "LYD"} size="xl" />,
        },
        {
            label: t("Status"),
            value: state.value?.status ? <StatusBadge status={state.value.status} /> : "—",
        },
        {
            label: t("Rail Code"),
            value: state.value?.railCode ? (
                <StatusBadge
                    status={state.value.railCode}
                    label={state.value.railCode}
                    toneOverride="neutral"
                    showDot={false}
                />
            ) : (
                "—"
            ),
        },
        { label: t("Expires In"), value: <CountdownText expiresAt={state.value?.expiresAt ?? ""} /> },
        { label: t("Screen Code"), value: code() || "—", mono: true },
        { label: t("Reference"), value: state.value?.reference || "—", mono: true },
        { label: t("Updated At"), value: state.value?.updatedAt || "—" },
    ];

    return () => (
        <div
            style={{
                minHeight: "100vh",
                padding: "24px",
                background: "var(--pg-bg-canvas)",
            }}
        >
            <div style={{ width: "100%", maxWidth: "720px", margin: "0 auto", display: "flex", flexDirection: "column", gap: "16px" }}>
                <PageHeader title={t("POS Screen")} subtitle={state.value?.merchantName ?? ""}>
                        <div style={{ display: "flex", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                            <StatusBadge
                                status={connected.value ? "LIVE" : "PENDING"}
                                label={connected.value ? t("Live") : t("Pending")}
                                toneOverride={connected.value ? "success" : "warning"}
                            />
                            {canCancel.value && (
                                <PgButton
                                    variant="outlined"
                                    color="error"
                                    size="small"
                                    loading={cancelling.value}
                                    onClick={() => void cancelPayment()}
                                    style={{ height: "32px" }}
                                >
                                    {t("Cancel payment")}
                                </PgButton>
                            )}
                            <PgButton
                                variant="outlined"
                                size="small"
                                onClick={() => void load()}
                                style={{ height: "32px" }}
                            >
                                {t("Refresh")}
                            </PgButton>
                        </div>
                </PageHeader>

                {error.value ? (
                    <SurfaceCard>
                        <StateView error={error.value} onRetry={() => void load()} />
                    </SurfaceCard>
                ) : loading.value ? (
                    <SurfaceCard>
                        <StateView loading={true} />
                    </SurfaceCard>
                ) : state.value ? (
                    <>
                        <SurfaceCard>
                            <SurfaceCardText>
                                <DescriptionList
                                    columns={1}
                                    items={detailItems()}
                                />
                                {state.value?.linkKey && (
                                    <div style={{ marginTop: "16px", display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                        <span style={{ fontSize: "12.5px", color: "var(--pg-ink-muted)" }}>{t("Link")}</span>
                                        <MonoRef value={state.value.linkKey} truncate={42} />
                                    </div>
                                )}
                            </SurfaceCardText>
                        </SurfaceCard>

                        <SurfaceCard title={t("Scan to pay")}>
                            {state.value?.linkKey ? (
                                <div
                                    style={{
                                        display: "flex",
                                        flexDirection: "column",
                                        alignItems: "center",
                                        gap: "12px",
                                    }}
                                >
                                    {qrDataUrl.value ? (
                                        <img
                                            src={qrDataUrl.value}
                                            alt={t("QR code")}
                                            width="280"
                                            height="280"
                                            class="pos-qr"
                                        />
                                    ) : (
                                        <StateView loading={true} minHeight="160px" />
                                    )}
                                    <MonoRef value={qrUrl.value} truncate={48} />
                                </div>
                            ) : (
                                <EmptyState
                                    icon="mdi-qrcode"
                                    title={t("No payment link yet")}
                                    description={t("The QR code appears when a customer starts a payment.")}
                                />
                            )}
                        </SurfaceCard>
                    </>
                ) : (
                    <SurfaceCard>
                        <EmptyState
                            icon="mdi-monitor-off"
                            title={t("No Data Found")}
                            description={t("Waiting for a customer payment.")}
                        />
                    </SurfaceCard>
                )}
            </div>
        </div>
    );
}, { rerender: true });

export default PosScreenPage;
