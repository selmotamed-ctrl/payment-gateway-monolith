import { getBaseUrl } from "@/constants/baseUrl";
import { trackCheckoutWindow } from "@/utils/security/checkoutWindow";
import { useReceipt } from "@/utils/useReceipt";
import brandMark from "@/assets/images/logo.svg";
import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useRoute } from "vue-router";
import { PgAlert, PgButton, PgIcon, PgProviderBadge, PgSpinner } from "@pg/ui";
import { ThemedText } from "@pg/ui";
import { StateView } from "@pg/ui";
import {
    paySummaryProviderInput,
    paySummaryTestModeNotice,
    resolveCheckoutPlane,
    resolveSandboxInspectorVisibility,
    resolveTestMode,
    railProviderInput,
    resolveRailSandboxInspectorVisibility,
    TEST_MODE_NOTICE_KEY,
} from "@/utils/sandboxCapability";
import CheckoutLayout from "@/layouts/checkout";
import { RailCards } from "@/components/rail-cards";
import { RailFieldForm } from "@/components/rail-fields";
import { OtpFormRenderer } from "@/components/renderers/OtpFormRenderer";
import { RedirectRenderer, isAllowedRedirect } from "@/components/renderers/RedirectRenderer";
import { EmbeddedWidgetRenderer } from "@/components/renderers/EmbeddedWidgetRenderer";
import { QrOrCodeRenderer } from "@/components/renderers/QrOrCodeRenderer";
import { PushOrTransferRenderer } from "@/components/renderers/PushOrTransferRenderer";
import { PerRailInstructionsBanner } from "@/components/help/PerRailInstructionsBanner";
import { CheckoutHelpDrawer } from "@/components/help/CheckoutHelpDrawer";
import { SandboxCheckoutInspector } from "@/features/sandbox/SandboxCheckoutInspector";
import { PgThemeMenu as ThemeMenu } from "@pg/ui";
import type {
    AttemptSnapshot,
    AttemptStatus,
    ClientAction,
    InitiateResponse,
    PayLinkSummary,
    RailDescriptor,
    SandboxAccountItem,
} from "@/components/renderers/types";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiError } from "@/utils/errors/extractor";
import {
    declineMessageKey,
    errorKeyForCode,
    isDefinitivePreProviderRejection,
    isRetryableRailError,
    resolveUnavailabilityReason,
    unavailabilityCopyFor,
} from "@/utils/security/errorMessages";
import {
    clearAttemptId,
    clearIdempotencyKey,
    generateIdempotencyKey,
    getOrCreateIdempotencyKey,
    loadAttemptId,
    intentStorageKey,
    saveAttemptId,
} from "@/utils/security/idempotency";
import { isTerminalStatus, startStatusPolling } from "@/utils/security/statusPolling";
import { showSnackBar } from "@/utils/snackBar";
import { buildRailFormSchema, normalizeFormValues } from "@/utils/zReady";
import { formatAmount } from "@/utils/money";
import { usePayerGuidance } from "@/utils/payerGuidance";
import { adaptedLocale, setLocale } from "@/plugins/localization";

import { DescriptionList, MonoRef, StatusBadge, SurfaceCard, type DescriptionItem } from "@pg/ui";
type Phase = "SUMMARY" | "FORM" | "UNAVAILABLE" | "ACTION" | "CONFIRMING" | "RECEIPT" | "ERROR";

/**
 * The payer edge rejects every monetary field (any depth) in a client-event
 * payload: money always comes from the payment link, never the browser. Widget
 * SDKs (Fake Rails included) often echo `amount`/`currency` back, so the values
 * are dropped here instead of failing the whole hint with `400 AMOUNT_NOT_ACCEPTED`.
 */
const FORBIDDEN_MONETARY_KEYS: ReadonlySet<string> = new Set([
    "amount",
    "amountminor",
    "amountmajor",
    "amountlyd",
    "amountminorunits",
    "currency",
    "currencycode",
    "total",
    "totalamount",
    "fee",
    "fees",
    "commission",
    "commissionamount",
    "exchangerate",
    "price",
    "netamount",
    "grossamount",
    "debitamount",
    "creditamount",
]);

const normalizeFieldName = (value: string): string => value.toLowerCase().replace(/[^a-z0-9]/g, "");

const stripMonetaryFields = (value: unknown, depth = 0): unknown => {
    if (depth > 8 || value === null || typeof value !== "object") {
        return value;
    }
    if (Array.isArray(value)) {
        return value.map((entry) => stripMonetaryFields(entry, depth + 1));
    }
    const output: Record<string, unknown> = {};
    for (const [key, entry] of Object.entries(value as Record<string, unknown>)) {
        if (FORBIDDEN_MONETARY_KEYS.has(normalizeFieldName(key))) {
            continue;
        }
        output[key] = stripMonetaryFields(entry, depth + 1);
    }
    return output;
};

const CANCEL_EVENTS: ReadonlySet<string> = new Set(["cancel", "cancelled", "cancelcallback", "fakerailscancel", "fakerailscancelled"]);

const actionExpiry = (action: ClientAction | null): string | null => {
    if (!action) {
        return null;
    }
    return "expires_at" in action && typeof action.expires_at === "string" ? action.expires_at : null;
};

const PayPage = dc(() => {
    const { t } = useLocale();
    const route = useRoute();
    const receipt = useReceipt();

    const summary = ref<PayLinkSummary | null>(null);
    const loading = ref(true);
    const loadError = ref<string | null>(null);
    const loadErrorStatus = ref<number | null>(null);
    const unavailability = ref<{ reason: string; details?: Record<string, unknown> | unknown[] | null; reference?: string | null } | null>(null);

    const phase = ref<Phase>("SUMMARY");
    const selectedRail = ref<RailDescriptor | null>(null);
    const formValues = ref<Record<string, string>>({});
    const formErrors = ref<Record<string, string>>({});
    const actionError = ref<string | null>(null);
    const submitting = ref(false);
    const guide = usePayerGuidance();
    const changing = ref(false);
    const uncertain = ref(false);
    const methods = computed(() => {
        const rail = selectedRail.value;
        return rail ? [rail] : (summary.value?.visibleRails ?? []);
    });
    const selectRail = (rail: RailDescriptor) => {
        if (submitting.value || selectedRail.value || attempt.value || uncertain.value) return;
        selectedRail.value = rail;
        actionError.value = null;
        void guide(".payer-entry input, .payer-entry [role=combobox], .payer-entry button");
    };
    const changeRail = () => {
        if (submitting.value || attempt.value || uncertain.value) return;
        if (!changing.value && Object.values(formValues.value).some(Boolean)) {
            changing.value = true;
            void guide(".payer-change button", true);
            return;
        }
        changing.value = false;
        selectedRail.value = null;
        formValues.value = {};
        formErrors.value = {};
        actionError.value = null;
        void guide(".pg-rail-choice [role=radio]", true);
    };

    const attempt = ref<AttemptSnapshot | null>(null);
    const clientAction = ref<ClientAction | null>(null);
    const attemptStatus = ref<AttemptStatus>("CREATED");
    const reference = ref<string | null>(null);
    const helpOpen = ref(false);
    watch(phase, (next, previous) => {
        if (previous !== "SUMMARY" && !loading.value && !helpOpen.value) {
            void guide(next === "FORM" ? ".pg-rail-choice [role=radio]" : ".payer-task", true);
        }
    });

    const resendAttemptsRemaining = ref<number | null>(null);
    const resendAvailableInSeconds = ref<number | null>(null);
    const resendNonce = ref(0);
    const resending = ref(false);
    const proofUploading = ref(false);
    const cancelledByPayer = ref(false);
    // A persisted redirect action must not send the payer away again on reload.
    const resumedAction = ref(false);
    const updatesDegraded = ref(false);

    let stream: EventSource | null = null;
    let manualController: AbortController | null = null;
    // Invalidates callbacks from an older stream after a reset/attempt switch.
    let streamEpoch = 0;
    let loadEpoch = 0;
    let loadController: AbortController | null = null;
    let attemptEpoch = 0;
    let cancelling = false;
    let countdownTimer: number | null = null;
    let expiresAt: number | null = null;
    const remainingSeconds = ref<number | null>(null);
    let lastExpiryIso: string | null = null;
    // Populated by the `id:` frame field. The browser's own EventSource
    // reconnect sends this as `Last-Event-ID`; it is kept for diagnostics and
    // for any manual reconnect.
    let lastEventId: string | null = null;

    let poller: { stop: () => void } | null = null;
    // One confirm key per distinct OTP intent; reused on retry of the same OTP.
    let confirmIntent: { otp: string; key: string } | null = null;

    // Never show raw server text: map the error code to a translated message.
    const safeError = (e: unknown): string => {
        const extracted = extractApiError(e);
        return t(errorKeyForCode(extracted?.code, extracted?.status, extracted?.details));
    };

    const unavailabilityCopy = computed(() => {
        if (!unavailability.value) return null;
        return unavailabilityCopyFor(unavailability.value.reason, unavailability.value.details);
    });

    // Show rail-level provider tags only when rails differ or the link is in test/sandbox mode,
    // keeping Live customer checkout uncluttered and merchant-grade.
    const showRailProviderBadges = computed(() => {
        if (testMode.value) return true;
        const rails = summary.value?.visibleRails ?? [];
        const sources = new Set(
            rails.map((rail) => {
                const p = railProviderInput(rail as any, summary.value);
                return `${(p as any)?.providerSource ?? ""}:${(p as any)?.providerEnvironment ?? ""}`;
            }),
        );
        return sources.size > 1;
    });

    const failureDetailKey = computed(() => {
        if (cancelledByPayer.value || attemptStatus.value === "CANCELLED") {
            return "You cancelled this payment. You can try another method.";
        }
        if (attemptStatus.value === "EXPIRED") return "Payment Attempt Expired";
        if (attemptStatus.value === "REFUNDED") return "This payment has been refunded.";
        if (attemptStatus.value === "PARTIALLY_REFUNDED") return "This payment has been partially refunded.";
        if (attemptStatus.value === "DISPUTED") return "This payment is under dispute.";
        if (attemptStatus.value === "FAILED" && attempt.value?.canonicalError) {
            return declineMessageKey(attempt.value.canonicalError);
        }
        return "We could not complete this payment right now";
    });

    const linkKey = computed(() => String(route.params.linkKey ?? ""));
    const currentLocale = computed<"ar" | "en">(() => (adaptedLocale.current.value === "ar" ? "ar" : "en"));
    const complianceHold = computed(() => attempt.value?.substatus === "AML_HOLD");

    const resetResendState = () => {
        resendAttemptsRemaining.value = null;
        resendAvailableInSeconds.value = null;
        resending.value = false;
    };

    const clearCountdown = () => {
        if (countdownTimer !== null) {
            window.clearInterval(countdownTimer);
            countdownTimer = null;
        }
        expiresAt = null;
        lastExpiryIso = null;
        remainingSeconds.value = null;
    };

    const abortLoad = () => {
        loadEpoch += 1;
        loadController?.abort();
        loadController = null;
    };

    const resumeAttempt = async (epoch: number, activeLinkKey: string, signal?: AbortSignal) => {
        const savedId = loadAttemptId(activeLinkKey);
        uncertain.value = false;
        if (!savedId) {
            // An interrupted initiate may have reached the provider without returning an ID.
            try {
                uncertain.value = Boolean(sessionStorage.getItem(intentStorageKey("initiate", activeLinkKey)));
            } catch {
                /* storage is optional */
            }
            return;
        }
        try {
            const response = await api.get(urlsMap.payLogs(activeLinkKey, savedId), { signal });
            if (epoch !== loadEpoch || linkKey.value !== activeLinkKey || signal?.aborted) {
                return;
            }
            const snapshot = (response.data?.data ?? response.data) as AttemptSnapshot;
            if (snapshot?.attemptId !== savedId || !snapshot.status) {
                uncertain.value = true;
                return;
            }
            actionError.value = null;
            resumedAction.value = true;
            reference.value = snapshot.reference ?? null;
            phase.value = "ACTION";
            applySnapshot(snapshot);
            if (!isTerminalStatus(snapshot.status)) {
                openStream(snapshot.attemptId);
            }
        } catch (e) {
            if (epoch !== loadEpoch || linkKey.value !== activeLinkKey || signal?.aborted) {
                return;
            }
            const extracted = extractApiError(e);
            // Only a deleted/unknown attempt invalidates the saved id. A network
            // blip or a 5xx must not silently throw the payer's attempt away.
            if (extracted?.status === 404) {
                clearAttemptId(activeLinkKey);
                clearIdempotencyKey("initiate", activeLinkKey);
                return;
            }
            uncertain.value = true;
            actionError.value = safeError(e);
        }
    };

    const loadSummary = async () => {
        abortLoad();
        const epoch = loadEpoch;
        const activeLinkKey = linkKey.value;
        const controller = new AbortController();
        loadController = controller;
        loading.value = true;
        loadError.value = null;
        loadErrorStatus.value = null;
        unavailability.value = null;
        try {
            const response = await api.get(urlsMap.payLink(activeLinkKey), { signal: controller.signal });
            if (epoch !== loadEpoch || linkKey.value !== activeLinkKey) {
                return;
            }
            const payload = response.data?.data ?? response.data ?? {};
            summary.value = payload.summary ?? payload;

            // Never preselect a payment method: the payer must make that decision explicitly.
            // Always resume a payer's own saved attempt BEFORE checking new-payment availability,
            // so a payer can still view their in-progress payment or download their receipt even
            // when the link has no free slots left or is COMPLETED.
            selectedRail.value = null;
            phase.value = "FORM";
            await resumeAttempt(epoch, activeLinkKey, controller.signal);
            if (epoch !== loadEpoch || linkKey.value !== activeLinkKey || controller.signal.aborted) {
                return;
            }
            if (!attempt.value && !uncertain.value && summary.value?.canPay === false) {
                const reason = resolveUnavailabilityReason(
                    summary.value.unavailabilityReason ?? summary.value.status,
                    { status: summary.value.entityStatus },
                );
                unavailability.value = {
                    reason,
                    details: summary.value.entityStatus ? { status: summary.value.entityStatus } : null,
                    reference: null,
                };
                phase.value = "UNAVAILABLE";
            }
        } catch (e) {
            if (epoch !== loadEpoch || linkKey.value !== activeLinkKey || controller.signal.aborted) {
                return;
            }
            loadErrorStatus.value = extractApiError(e)?.status ?? null;
            loadError.value = safeError(e);
            phase.value = "ERROR";
        } finally {
            if (loadController === controller) {
                loadController = null;
            }
            if (epoch === loadEpoch && linkKey.value === activeLinkKey) {
                loading.value = false;
            }
        }
    };

    void loadSummary();

    watch(linkKey, () => {
        resetAttemptState();
        formValues.value = {};
        changing.value = false;
        summary.value = null;
        selectedRail.value = null;
        void loadSummary();
    });

    // The summary's top-level quote belongs to the FIRST method only.
    // After a refresh, logs carry the amount actually charged for this attempt.
    const currency = computed(() => attempt.value?.currency ?? summary.value?.currency ?? "");
    const variableFees = computed(
        () =>
            !selectedRail.value &&
            !attempt.value &&
            summary.value?.visibleRails?.some((rail) => rail.fee && rail.fee.totalCharged !== summary.value?.totalAmount),
    );
    const quotedAmount = computed(() => {
        const fee = selectedRail.value?.fee;
        return attempt.value?.amount ?? (fee ? fee.totalCharged : summary.value?.totalAmount);
    });
    const total = computed(() => {
        const amount = quotedAmount.value;
        if (!currency.value || !amount || !/^\d+(?:\.\d+)?$/.test(amount)) return "";
        return formatAmount(amount, currency.value);
    });

    const breakdownItems = computed<DescriptionItem[]>(() => {
        const data = summary.value;
        if (!data) {
            return [];
        }
        const items: DescriptionItem[] = [
            {
                label: t("Amount"),
                value: data.baseAmount,
                money: true,
                currency: currency.value,
            },
        ];
        if (data.feeBearerMode !== "MERCHANT_ABSORBS") {
            items.push({
                label: data.feeBearerMode === "SPLIT" ? `${t("Service Fee")} (${data.splitPercent ?? "0"}%)` : t("Service Fee"),
                value: selectedRail.value?.fee?.payerSurcharge ?? data.feeAmount,
                money: true,
                currency: currency.value,
            });
        }
        // The charged total is already the strongest value above; repeating it in the breakdown
        // adds a line without adding information.
        return items;
    });

    const validate = (): boolean => {
        const rail = selectedRail.value;
        if (!rail) {
            return false;
        }
        const normalized = normalizeFormValues(rail.fields ?? [], formValues.value);
        // The server regex is authoritative; the seeded NeomPay wallet format is
        // only a fallback for that rail, never a rule for every wallet rail.
        const schema = buildRailFormSchema(rail.fields ?? [], { railCode: rail.code });
        const result = schema.safeParse(normalized);
        if (result.success) {
            formValues.value = normalized;
            formErrors.value = {};
            return true;
        }
        const errors: Record<string, string> = {};
        for (const issue of result.error.issues) {
            const key = String(issue.path[0] ?? "");
            if (key && !errors[key]) {
                errors[key] = issue.message;
            }
        }
        formErrors.value = errors;
        void guide('.payer-entry [aria-invalid="true"]', true);
        return false;
    };

    const closeStream = () => {
        streamEpoch += 1;
        stream?.close();
        stream = null;
        manualController?.abort();
        manualController = null;
        poller?.stop();
        poller = null;
    };

    const startPolling = (attemptId: string) => {
        const activeLinkKey = linkKey.value;
        poller?.stop();
        poller = startStatusPolling<AttemptSnapshot>({
            fetchSnapshot: async () => {
                const response = await api.get(urlsMap.payLogs(activeLinkKey, attemptId));
                return (response.data?.data ?? response.data) as AttemptSnapshot;
            },
            onSnapshot: (snapshot) => applySnapshot(snapshot),
        });
    };

    const applyEventPayload = (raw: string) => {
        try {
            const payload = JSON.parse(raw);
            const snapshot = (payload.attempt ?? payload) as AttemptSnapshot;
            applySnapshot(snapshot);
        } catch {
            actionError.value = t("Something went wrong");
        }
    };

    /**
     * A manual SSE resume for browsers that closed the EventSource permanently.
     * EventSource cannot set request headers, so the replay needs a `fetch` that
     * sends the recorded `Last-Event-ID` (the edge forwards it to core).
     */
    const openManualStream = async (attemptId: string, lastId: string): Promise<boolean> => {
        if (typeof fetch === "undefined" || !lastId) {
            return false;
        }
        const controller = new AbortController();
        manualController = controller;
        try {
            const response = await fetch(urlsMap.payStatusStream(linkKey.value, attemptId), {
                headers: { Accept: "text/event-stream", "Last-Event-ID": lastId },
                cache: "no-store",
                signal: controller.signal,
            });
            if (!response.ok || !response.body) {
                controller.abort();
                manualController = null;
                return false;
            }
            updatesDegraded.value = false;
            const reader = response.body.getReader();
            const decoder = new TextDecoder();
            const consumeFrame = (frame: string) => {
                let eventName = "message";
                const dataLines: string[] = [];
                for (const rawLine of frame.split(/\r?\n/)) {
                    if (rawLine.startsWith("id:")) {
                        const id = rawLine.slice(3).trim();
                        if (id) {
                            lastEventId = id;
                        }
                    } else if (rawLine.startsWith("event:")) {
                        eventName = rawLine.slice(6).trim();
                    } else if (rawLine.startsWith("data:")) {
                        dataLines.push(rawLine.slice(5).replace(/^ /, ""));
                    }
                }
                if (dataLines.length && (eventName === "status" || eventName === "message")) {
                    applyEventPayload(dataLines.join("\n"));
                }
            };
            const pump = async () => {
                let buffer = "";
                for (;;) {
                    const { value, done } = await reader.read();
                    if (done) {
                        break;
                    }
                    buffer += decoder.decode(value, { stream: true });
                    const separator = /\r?\n\r?\n/;
                    let match: RegExpExecArray | null = separator.exec(buffer);
                    while (match) {
                        consumeFrame(buffer.slice(0, match.index));
                        buffer = buffer.slice(match.index + match[0].length);
                        match = separator.exec(buffer);
                    }
                }
            };
            void pump()
                .catch(() => undefined)
                .finally(() => {
                    if (controller.signal.aborted) {
                        return;
                    }
                    manualController = null;
                    if (!isTerminalStatus(attemptStatus.value)) {
                        updatesDegraded.value = true;
                        startPolling(attemptId);
                    }
                });
            return true;
        } catch {
            if (manualController === controller) {
                manualController = null;
            }
            return false;
        }
    };

    const openStream = (attemptId: string) => {
        closeStream();
        const epoch = ++streamEpoch;
        updatesDegraded.value = false;
        lastEventId = null;
        if (typeof EventSource === "undefined") {
            startPolling(attemptId);
            return;
        }
        stream = new EventSource(urlsMap.payStatusStream(linkKey.value, attemptId));
        const handleFrame = (event: MessageEvent) => {
            if (epoch !== streamEpoch) {
                return;
            }
            if (typeof event.lastEventId === "string" && event.lastEventId) {
                lastEventId = event.lastEventId;
            }
            updatesDegraded.value = false;
            applyEventPayload(event.data);
        };
        // core emits the progress as a named `status` event, not the default
        // `message` event; handle both so the payer sees intermediate states.
        stream.addEventListener("status", handleFrame as EventListener);
        stream.onmessage = handleFrame;
        stream.onopen = () => {
            if (epoch === streamEpoch) {
                updatesDegraded.value = false;
            }
        };
        stream.onerror = () => {
            if (!stream || epoch !== streamEpoch) {
                return;
            }
            if (stream.readyState === EventSource.CLOSED) {
                // No automatic retry is possible (non-2xx, wrong content type).
                // Try one manual resume with the recorded `Last-Event-ID`, then
                // fall back to polling the logs endpoint.
                stream = null;
                if (!isTerminalStatus(attemptStatus.value)) {
                    updatesDegraded.value = true;
                    void openManualStream(attemptId, lastEventId ?? "").then((resumed) => {
                        if (epoch !== streamEpoch) {
                            return;
                        }
                        if (!resumed) {
                            startPolling(attemptId);
                        }
                    });
                }
                return;
            }
            // CONNECTING: the browser retries on its own and replays the stream
            // with the `Last-Event-ID` it recorded. Keep the payer informed, but
            // do not close the stream (closing disables that resume path).
            updatesDegraded.value = true;
        };
    };

    let fetchedFailedDetailsFor: string | null = null;
    const hydrateTerminalFailure = (attemptId: string) => {
        if (fetchedFailedDetailsFor === attemptId) return;
        fetchedFailedDetailsFor = attemptId;
        const activeLinkKey = linkKey.value;
        const epoch = attemptEpoch;
        void api
            .get(urlsMap.payLogs(activeLinkKey, attemptId))
            .then((response) => {
                if (epoch !== attemptEpoch || linkKey.value !== activeLinkKey || attempt.value?.attemptId !== attemptId) {
                    return;
                }
                const snapshot = (response.data?.data ?? response.data) as AttemptSnapshot;
                if (snapshot?.canonicalError && attempt.value) {
                    attempt.value = { ...attempt.value, canonicalError: snapshot.canonicalError };
                }
            })
            .catch(() => undefined);
    };

    const applySnapshot = (snapshot: AttemptSnapshot) => {
        const previousAttemptId = attempt.value?.attemptId ?? null;
        const sameAttempt = previousAttemptId !== null && previousAttemptId === snapshot.attemptId;
        if (sameAttempt && isTerminalStatus(attemptStatus.value) && !isTerminalStatus(snapshot.status)) return;
        const previous = sameAttempt ? attempt.value : null;
        // Status frames are sparse: keep the fields only the logs endpoint returns
        // (OTP attempts used, public outputs, canonicalError) for the same attempt.
        attempt.value = {
            ...snapshot,
            amount: snapshot.amount ?? previous?.amount,
            currency: snapshot.currency ?? previous?.currency,
            otpAttempts: snapshot.otpAttempts ?? previous?.otpAttempts,
            publicOutputs: snapshot.publicOutputs ?? previous?.publicOutputs,
            canonicalError: snapshot.canonicalError ?? previous?.canonicalError ?? null,
        };
        attemptStatus.value = snapshot.status;
        if (snapshot.clientAction) {
            clientAction.value = snapshot.clientAction;
        } else if (!sameAttempt) {
            // A different (or first) attempt with no action must not inherit the
            // previous attempt's OTP/redirect/QR screen.
            clientAction.value = null;
        }
        if (snapshot.reference) {
            reference.value = snapshot.reference;
        }
        const expiry = actionExpiry(snapshot.clientAction ?? null) ?? (sameAttempt ? actionExpiry(clientAction.value) : null);
        if (expiry) {
            if (expiry !== lastExpiryIso) {
                startCountdown(expiry);
            }
        } else if (snapshot.clientAction || !sameAttempt) {
            clearCountdown();
        }
        if (isTerminalStatus(snapshot.status)) {
            confirmIntent = null;
            clearAttemptId(linkKey.value);
            clearIdempotencyKey("initiate", linkKey.value);
            clearCountdown();
            closeStream();
            for (const field of selectedRail.value?.fields ?? []) {
                if (field.sensitivity === "PAN" || field.sensitivity === "SENSITIVE" || field.inputType === "otp") {
                    delete formValues.value[field.key];
                }
            }
            if (snapshot.status === "FAILED" && !attempt.value.canonicalError && snapshot.attemptId) {
                hydrateTerminalFailure(snapshot.attemptId);
            }
            phase.value = snapshot.status === "SUCCEEDED" ? "RECEIPT" : "ERROR";
            return;
        }
        // A captured payment under an AML hold is not settled until compliance
        // releases it; do not keep asking the payer to confirm.
        if (snapshot.substatus === "AML_HOLD" && !isTerminalStatus(snapshot.status)) {
            phase.value = "CONFIRMING";
            return;
        }
        if (["VERIFYING", "UNKNOWN", "AUTHORIZING"].includes(snapshot.status)) {
            phase.value = "CONFIRMING";
        }
        if (snapshot.status === "AWAITING_CUSTOMER") {
            phase.value = "ACTION";
        }
    };

    const startCountdown = (isoDate?: string | null) => {
        if (countdownTimer !== null) {
            window.clearInterval(countdownTimer);
            countdownTimer = null;
        }
        if (!isoDate) {
            expiresAt = null;
            lastExpiryIso = null;
            remainingSeconds.value = null;
            return;
        }
        lastExpiryIso = isoDate;
        expiresAt = new Date(isoDate).getTime();
        const tick = () => {
            if (expiresAt === null) {
                return;
            }
            remainingSeconds.value = Math.max(0, Math.round((expiresAt - Date.now()) / 1000));
        };
        tick();
        countdownTimer = window.setInterval(tick, 1000);
    };

    const resetAttemptState = () => {
        attemptEpoch += 1;
        cancelling = false;
        closeStream();
        clearCountdown();
        confirmIntent = null;
        attempt.value = null;
        clientAction.value = null;
        attemptStatus.value = "CREATED";
        reference.value = null;
        actionError.value = null;
        formErrors.value = {};
        submitting.value = false;
        resetResendState();
        proofUploading.value = false;
        cancelledByPayer.value = false;
        resumedAction.value = false;
        updatesDegraded.value = false;
        lastEventId = null;
        fetchedFailedDetailsFor = null;
        unavailability.value = null;
        phase.value = "FORM";
    };

    const initiate = async () => {
        const rail = selectedRail.value;
        if (!rail || !total.value || submitting.value || uncertain.value || attempt.value || changing.value) {
            return;
        }
        if (!validate()) {
            return;
        }
        const activeLinkKey = linkKey.value;
        const epoch = attemptEpoch;
        submitting.value = true;
        actionError.value = null;
        try {
            const response = await api.post(urlsMap.payInitiate(activeLinkKey), {
                railCode: rail.code,
                formData: formValues.value,
                idempotencyKey: getOrCreateIdempotencyKey("initiate", activeLinkKey),
            });
            if (epoch !== attemptEpoch || linkKey.value !== activeLinkKey) {
                return;
            }
            const payload = (response.data?.data ?? response.data ?? {}) as InitiateResponse;
            if (!payload.attemptId) {
                uncertain.value = true;
                void guide(".payer-task", true);
                return;
            }
            saveAttemptId(activeLinkKey, payload.attemptId);
            reference.value = payload.reference ?? null;
            // Older cores reported a successful INITIATE step as a paid attempt alongside
            // a customer action. Keep the attempt resumable until its status feed confirms it.
            const needsConfirmation = payload.status === "SUCCEEDED" && !!payload.clientAction;
            const status = needsConfirmation ? "VERIFYING" : payload.status ?? "CREATED";
            attemptStatus.value = status;
            clientAction.value = payload.clientAction ?? null;
            attempt.value = {
                attemptId: payload.attemptId,
                reference: payload.reference,
                status,
                canonicalError: payload.canonicalError ?? null,
                clientAction: payload.clientAction,
            };
            resumedAction.value = false;
            cancelledByPayer.value = false;
            resetResendState();
            clearCountdown();
            if (payload.clientAction && "expires_at" in payload.clientAction) {
                startCountdown(payload.clientAction.expires_at);
            }
            phase.value = "ACTION";
            applySnapshot(attempt.value);
            if (!isTerminalStatus(attemptStatus.value)) openStream(payload.attemptId);
        } catch (e) {
            if (epoch !== attemptEpoch || linkKey.value !== activeLinkKey) {
                return;
            }
            const extracted = extractApiError(e);
            const status = extracted?.status ?? 0;
            const code = extracted?.code ?? "";
            if (isDefinitivePreProviderRejection(code)) {
                // Definitive pre-provider rejection (already paid, slot held by another payer,
                // merchant/application/wallet paused/blocked/frozen, link expired/cancelled).
                // Nothing was initiated for this intent: show the tailored calm screen instead
                // of mislabelling the response as an uncertain lost payment.
                clearIdempotencyKey("initiate", activeLinkKey);
                uncertain.value = false;
                actionError.value = null;
                unavailability.value = {
                    reason: resolveUnavailabilityReason(code, extracted?.details),
                    details: extracted?.details ?? null,
                    reference: extracted?.reference ?? null,
                };
                phase.value = "UNAVAILABLE";
                void guide(".payer-task", true);
            } else if (isRetryableRailError(code)) {
                clearIdempotencyKey("initiate", activeLinkKey);
                uncertain.value = false;
                actionError.value = safeError(e);
            } else if (status >= 400 && status < 500 && status !== 408 && status !== 409 && status !== 429) {
                // Definitive 4xx (validation, guard block): this intent is dead, next click is fresh.
                clearIdempotencyKey("initiate", activeLinkKey);
                actionError.value = safeError(e);
            } else {
                // Ambiguous outcome (network drop, 408, 429, 5xx, unknown 409): keep intent locked.
                uncertain.value = true;
                actionError.value = safeError(e);
                void guide(".payer-task", true);
            }
        } finally {
            if (epoch === attemptEpoch && linkKey.value === activeLinkKey) {
                submitting.value = false;
            }
        }
    };

    const confirmOtp = async (otp: string) => {
        const current = attempt.value;
        if (!current || cancelling || submitting.value || isTerminalStatus(attemptStatus.value)) {
            return;
        }
        const activeLinkKey = linkKey.value;
        const activeAttemptId = current.attemptId;
        const epoch = attemptEpoch;
        if (!confirmIntent || confirmIntent.otp !== otp) {
            confirmIntent = { otp, key: generateIdempotencyKey() };
        }
        const idempotencyKey = confirmIntent.key;
        submitting.value = true;
        actionError.value = null;
        try {
            const response = await api.post(urlsMap.payConfirm(activeLinkKey, activeAttemptId), {
                otp,
                idempotencyKey,
            });
            if (
                epoch !== attemptEpoch ||
                linkKey.value !== activeLinkKey ||
                attempt.value?.attemptId !== activeAttemptId ||
                isTerminalStatus(attemptStatus.value)
            ) {
                return;
            }
            const payload = (response.data?.data ?? response.data ?? {}) as AttemptSnapshot;
            resumedAction.value = false;
            applySnapshot(payload);
            if (payload.status === "AWAITING_CUSTOMER" && payload.canonicalError === "RETRYABLE_OTP") {
                // The provider definitively rejected this code. A deliberate retry is a new
                // intent, while ambiguous network failures still keep their original key.
                confirmIntent = null;
                actionError.value = t("Invalid Code");
                void guide('[autocomplete="one-time-code"]');
            }
            if (["VERIFYING", "UNKNOWN"].includes(payload.status)) {
                phase.value = "CONFIRMING";
            }
        } catch (e) {
            if (
                epoch !== attemptEpoch ||
                linkKey.value !== activeLinkKey ||
                attempt.value?.attemptId !== activeAttemptId ||
                isTerminalStatus(attemptStatus.value)
            ) {
                return;
            }
            const extracted = extractApiError(e);
            if (isDefinitivePreProviderRejection(extracted?.code)) {
                clearAttemptId(activeLinkKey);
                clearIdempotencyKey("initiate", activeLinkKey);
                closeStream();
                clearCountdown();
                unavailability.value = {
                    reason: resolveUnavailabilityReason(extracted?.code, extracted?.details),
                    details: extracted?.details ?? null,
                    reference: extracted?.reference ?? reference.value,
                };
                actionError.value = null;
                phase.value = "UNAVAILABLE";
                void guide(".payer-task", true);
                return;
            }
            actionError.value = safeError(e);
        } finally {
            if (epoch === attemptEpoch && linkKey.value === activeLinkKey) {
                submitting.value = false;
            }
        }
    };

    const resendOtp = async () => {
        const current = attempt.value;
        if (!current || resending.value || isTerminalStatus(attemptStatus.value)) {
            return;
        }
        const activeLinkKey = linkKey.value;
        const activeAttemptId = current.attemptId;
        const epoch = attemptEpoch;
        resending.value = true;
        actionError.value = null;
        try {
            const response = await api.post(urlsMap.payResend(activeLinkKey, activeAttemptId), {});
            if (epoch !== attemptEpoch || linkKey.value !== activeLinkKey || attempt.value?.attemptId !== activeAttemptId) {
                return;
            }
            const payload = (response.data?.data ?? response.data ?? {}) as {
                resendAttemptsRemaining?: number;
                resendAvailableInSeconds?: number;
            };
            if (typeof payload.resendAttemptsRemaining === "number") {
                resendAttemptsRemaining.value = Math.max(0, payload.resendAttemptsRemaining);
            }
            if (typeof payload.resendAvailableInSeconds === "number") {
                resendAvailableInSeconds.value = Math.max(0, payload.resendAvailableInSeconds);
            }
            resendNonce.value += 1;
            showNotice("Code sent");
        } catch (e) {
            if (epoch !== attemptEpoch || linkKey.value !== activeLinkKey || attempt.value?.attemptId !== activeAttemptId) {
                return;
            }
            actionError.value = safeError(e);
        } finally {
            if (epoch === attemptEpoch && linkKey.value === activeLinkKey) {
                resending.value = false;
            }
        }
    };

    const cancelAttempt = async (options: { byPayer?: boolean } = {}) => {
        const current = attempt.value;
        if (!current || submitting.value || cancelling || isTerminalStatus(attemptStatus.value)) {
            return;
        }
        const activeLinkKey = linkKey.value;
        const activeAttemptId = current.attemptId;
        const epoch = attemptEpoch;
        cancelling = true;
        try {
            const response = await api.post(urlsMap.payCancel(activeLinkKey, activeAttemptId), {});
            if (
                epoch !== attemptEpoch ||
                linkKey.value !== activeLinkKey ||
                attempt.value?.attemptId !== activeAttemptId ||
                isTerminalStatus(attemptStatus.value)
            ) {
                return;
            }
            actionError.value = null;
            // A gateway can finish a payment while cancellation is in flight.
            const result = response.data?.data ?? response.data;
            if (result?.attemptId !== activeAttemptId || !result.status) {
                phase.value = "CONFIRMING";
                refreshAttempt();
                return;
            }
            cancelledByPayer.value = result.status === "CANCELLED" && options.byPayer !== false;
            applySnapshot({ ...current, status: result.status });
        } catch (e) {
            if (
                epoch !== attemptEpoch ||
                linkKey.value !== activeLinkKey ||
                attempt.value?.attemptId !== activeAttemptId ||
                isTerminalStatus(attemptStatus.value)
            ) {
                return;
            }
            actionError.value = safeError(e);
        } finally {
            if (epoch === attemptEpoch && linkKey.value === activeLinkKey) {
                cancelling = false;
            }
        }
    };

    // The edge contract is `{ event, payload, idempotencyKey }` and the event
    // names are the canonical `ClientAction` events, so the widget events are
    // translated here instead of being sent verbatim.
    const CLIENT_EVENT_ALIASES: Record<string, string> = {
        ready: "widgetEvent",
        widget_ready: "widgetEvent",
        widget_ready_event: "widgetEvent",
        fakerailsready: "widgetEvent",
        fakerailsresized: "widgetEvent",
        fakerailsstate: "widgetEvent",
        closed: "widgetEvent",
        widget_closed: "widgetEvent",
        complete: "completeCallback",
        completed: "completeCallback",
        complete_callback: "completeCallback",
        fakerailspaymentsucceeded: "completeCallback",
        fakerailscomplete: "completeCallback",
        fakerailssucceeded: "completeCallback",
        error: "errorCallback",
        error_callback: "errorCallback",
        cancel: "errorCallback",
        cancelled: "errorCallback",
        cancel_callback: "errorCallback",
        fakerailspaymentfailed: "errorCallback",
        fakerailsfailed: "errorCallback",
        fakerailscancelled: "errorCallback",
        fakerailscancel: "errorCallback",
        fakerailserror: "errorCallback",
        return: "returnHint",
        return_hint: "returnHint",
    };

    const sendClientEvent = async (event: string, data: Record<string, unknown>) => {
        const current = attempt.value;
        if (!current || isTerminalStatus(attemptStatus.value)) {
            return;
        }
        const activeLinkKey = linkKey.value;
        const activeAttemptId = current.attemptId;
        const epoch = attemptEpoch;
        const normalize = (value: string) =>
            value
                .trim()
                .toLowerCase()
                .replace(/[^a-z0-9]/g, "");
        const normalized = normalize(event);
        const aliasKey = Object.keys(CLIENT_EVENT_ALIASES).find((key) => normalize(key) === normalized);
        const canonical = aliasKey ? CLIENT_EVENT_ALIASES[aliasKey] : event;
        const cancelRequested = CANCEL_EVENTS.has(normalized);
        const payload = stripMonetaryFields(data) as Record<string, unknown>;
        const idempotencyScope = `${activeAttemptId}:${canonical}`;
        const idempotencyKey = getOrCreateIdempotencyKey("client-event", idempotencyScope);
        try {
            await api.post(urlsMap.payClientEvent(activeLinkKey, activeAttemptId), {
                event: canonical,
                payload,
                idempotencyKey,
            });
            clearIdempotencyKey("client-event", idempotencyScope);
        } catch (e) {
            if (
                epoch === attemptEpoch &&
                linkKey.value === activeLinkKey &&
                attempt.value?.attemptId === activeAttemptId &&
                !isTerminalStatus(attemptStatus.value)
            ) {
                actionError.value = safeError(e);
            }
        }
        if (
            cancelRequested &&
            epoch === attemptEpoch &&
            linkKey.value === activeLinkKey &&
            attempt.value?.attemptId === activeAttemptId &&
            !isTerminalStatus(attemptStatus.value)
        ) {
            // The provider's lightbox was closed/cancelled: reflect it on the
            // attempt instead of leaving it AWAITING_CUSTOMER until expiry.
            await cancelAttempt({ byPayer: true });
        }
    };

    const showNotice = (key: string) => {
        actionError.value = null;
        showSnackBar({ type: "success", message: t(key) });
    };

    const sandboxEnabled = computed(() => resolveRailSandboxInspectorVisibility(selectedRail.value, summary.value, linkKey.value));
    const executionPlane = computed(() => resolveCheckoutPlane(summary.value, linkKey.value));
    const testMode = computed(() => resolveTestMode(summary.value, linkKey.value));
    const providerInput = computed(() => railProviderInput(selectedRail.value, summary.value) ?? paySummaryProviderInput(summary.value));
    const selectedGatewayCode = computed(() => {
        const rail = selectedRail.value as (RailDescriptor & { routes?: Array<Record<string, any>>; provider?: Record<string, any> }) | null;
        const route = rail?.routes?.[0];
        return (
            route?.provider?.gatewayCode ??
            route?.provider?.gateway_code ??
            (rail?.provider?.gatewayCode as string | undefined) ??
            (rail?.provider?.gateway_code as string | undefined) ??
            route?.gatewayCode ??
            null
        );
    });
    const serverTestModeNotice = computed(() => (testMode.value ? (paySummaryTestModeNotice(summary.value) ?? TEST_MODE_NOTICE_KEY) : ""));

    const autoFillSandboxAccount = (account: SandboxAccountItem) => {
        const rail = selectedRail.value;
        if (!rail || submitting.value || uncertain.value || phase.value !== "FORM") return;
        const next: Record<string, string> = { ...formValues.value };
        for (const field of rail.fields ?? []) {
            const key = field.key.toLowerCase();
            const inputType = String(field.inputType ?? "").toLowerCase();
            if (inputType === "otp" || key.includes("otp") || key.includes("amount")) {
                next[field.key] = "";
            } else if (inputType === "select") {
                const options = field.options ?? [];
                next[field.key] = options.includes(account.identifier) ? account.identifier : (options[0] ?? "");
            } else if (/(cvv|cvc|pin|secret|password)/.test(key) || field.sensitivity === "SENSITIVE") {
                next[field.key] = account.secretPin;
            } else if (key.includes("expir")) {
                next[field.key] = account.expiry ?? "";
            } else if (
                field.sensitivity === "PAN" ||
                inputType === "phone" ||
                inputType === "wallet_id" ||
                /(card|pan|account|phone|mobile|wallet|msisdn|subscriber|identifier|voucher|serial)/.test(key)
            ) {
                next[field.key] = account.identifier;
            }
        }
        clearIdempotencyKey("initiate", linkKey.value);
        formValues.value = next;
        formErrors.value = {};
        showNotice("Sandbox test account applied");
    };

    const refreshAttempt = () => {
        const current = attempt.value;
        if (!current) return;
        const activeLinkKey = linkKey.value;
        const activeAttemptId = current.attemptId;
        const epoch = attemptEpoch;
        void api
            .get(urlsMap.payLogs(activeLinkKey, activeAttemptId))
            .then((response) => {
                if (epoch !== attemptEpoch || linkKey.value !== activeLinkKey || attempt.value?.attemptId !== activeAttemptId) {
                    return;
                }
                const snapshot = (response.data?.data ?? response.data) as AttemptSnapshot;
                applySnapshot(snapshot);
            })
            .catch((e) => {
                if (epoch !== attemptEpoch || linkKey.value !== activeLinkKey || attempt.value?.attemptId !== activeAttemptId) {
                    return;
                }
                actionError.value = safeError(e);
            });
    };

    const uploadProof = async (file: File | null) => {
        const current = attempt.value;
        if (!file || !current) {
            return;
        }
        const activeLinkKey = linkKey.value;
        const activeAttemptId = current.attemptId;
        const epoch = attemptEpoch;
        proofUploading.value = true;
        actionError.value = null;
        try {
            const body = new FormData();
            body.append("file", file);
            // The core endpoint is part of the proof-upload contract; it is only
            // called when the rail advertises `proof_upload_allowed`.
            await api.post(`v1/pay/${encodeURIComponent(activeLinkKey)}/logs/${encodeURIComponent(activeAttemptId)}/proof`, body);
            if (epoch === attemptEpoch && linkKey.value === activeLinkKey && attempt.value?.attemptId === activeAttemptId) {
                showNotice("Proof uploaded");
            }
        } catch (e) {
            if (epoch === attemptEpoch && linkKey.value === activeLinkKey && attempt.value?.attemptId === activeAttemptId) {
                actionError.value = safeError(e);
            }
        } finally {
            if (epoch === attemptEpoch && linkKey.value === activeLinkKey) {
                proofUploading.value = false;
            }
        }
    };

    // One per-document view identity per OTP attempt; keep it attached across transient
    // AUTHORIZING states (e.g. a rejected OTP returning to the form) so view keys are never orphaned.
    let trackedAttemptId: string | null = null;
    let stopWindowTracking: (() => void) | null = null;
    const clearWindowTracking = () => {
        stopWindowTracking?.();
        stopWindowTracking = null;
        trackedAttemptId = null;
    };
    watch(
        () => ({
            attemptId: attempt.value?.attemptId ?? null,
            status: attemptStatus.value,
            isOtp: clientAction.value?.kind === "SHOW_OTP_FORM",
            link: linkKey.value,
        }),
        ({ attemptId, status, isOtp, link }) => {
            if (!attemptId || isTerminalStatus(status)) {
                clearWindowTracking();
                return;
            }
            if (status === "AWAITING_CUSTOMER" && isOtp && trackedAttemptId !== attemptId) {
                clearWindowTracking();
                trackedAttemptId = attemptId;
                stopWindowTracking = trackCheckoutWindow(
                    `${getBaseUrl()}/${urlsMap.payCancel(link, attemptId)}`,
                    () =>
                        attemptStatus.value === "AWAITING_CUSTOMER" &&
                        !submitting.value &&
                        !cancelling &&
                        !uncertain.value,
                );
            }
        },
        { immediate: true },
    );

    onBeforeUnmount(() => {
        clearWindowTracking();
        abortLoad();
        attemptEpoch += 1;
        closeStream();
        clearCountdown();
    });

    const loadErrorTitle = computed(() =>
        loadErrorStatus.value === 404 || loadErrorStatus.value === 410
            ? t("This Payment Link Is No Longer Available")
            : t("We could not load this payment"),
    );

    const renderWaiting = () => (
        <div
            style={{
                display: "flex",
                flexDirection: "column",
                gap: "12px",
                alignItems: "center",
                minWidth: 0,
                textAlign: "center",
            }}
        >
            <PgSpinner indeterminate size={36} color="primary" />
            <ThemedText type="defaultSemiBold" style={{ fontSize: "16px" }}>
                {t("Waiting for the payment provider")}
            </ThemedText>
            <ThemedText style={{ fontSize: "13px", color: "var(--pg-ink-muted)" }}>
                {t("This page will update automatically when the provider returns the next step.")}
            </ThemedText>
            {actionError.value && (
                <PgAlert tone="danger" density="compact">
                    {actionError.value}
                </PgAlert>
            )}
            {renderReference()}
            <div style={{ display: "flex", gap: "8px", flexWrap: "wrap", justifyContent: "center" }}>
                <PgButton variant="tonal" onClick={refreshAttempt}>
                    {t("Check status now")}
                </PgButton>
                {attempt.value && !isTerminalStatus(attemptStatus.value) && (
                    <PgButton variant="text" onClick={() => void cancelAttempt()}>
                        {t("Cancel")}
                    </PgButton>
                )}
            </div>
        </div>
    );

    const renderAction = () => {
        const action = clientAction.value;
        if (!action) {
            // A reloaded attempt may not have a persisted client action (older
            // rows, sandbox/seed attempts). Show a live waiting state instead of
            // the empty "No Data Found" block.
            return renderWaiting();
        }
        switch (action.kind) {
            case "SHOW_OTP_FORM":
                return (
                    <OtpFormRenderer
                        action={action}
                        submitting={submitting.value}
                        resending={resending.value}
                        attemptsUsed={attempt.value?.otpAttempts ?? 0}
                        resendAttemptsRemaining={resendAttemptsRemaining.value}
                        resendAvailableInSeconds={resendAvailableInSeconds.value}
                        resendNonce={resendNonce.value}
                        error={actionError.value}
                        onSubmit={(otp: string) => void confirmOtp(otp)}
                        onResend={() => void resendOtp()}
                    />
                );
            case "HTTP_REDIRECT":
                return (
                    <RedirectRenderer
                        action={action}
                        allowlistedHosts={summary.value?.allowlistedRedirectHosts ?? []}
                        error={actionError.value}
                        autoRedirect={!resumedAction.value}
                    />
                );
            case "RENDER_EMBEDDED":
                return (
                    <EmbeddedWidgetRenderer
                        action={action}
                        error={actionError.value}
                        amount={quotedAmount.value ?? null}
                        currency={currency.value}
                        reference={reference.value}
                        language={currentLocale.value}
                        onReady={() => void sendClientEvent("ready", {})}
                        onCallback={(payload) => void sendClientEvent(payload.event, payload.data)}
                        onError={(message) => (actionError.value = message)}
                    />
                );
            case "SHOW_QR_OR_CODE":
                return <QrOrCodeRenderer action={action} error={actionError.value} />;
            case "SHOW_PUSH_OR_TRANSFER":
                return (
                    <PushOrTransferRenderer
                        action={action}
                        error={actionError.value}
                        proofUploading={proofUploading.value}
                        onProof={(file) => void uploadProof(file)}
                        onCancel={() => void cancelAttempt()}
                    />
                );
            default:
                return renderWaiting();
        }
    };

    const renderReference = () => {
        if (!reference.value) {
            return null;
        }
        return (
            <div
                style={{
                    display: "flex",
                    flexDirection: "column",
                    alignItems: "center",
                    gap: "6px",
                    maxWidth: "100%",
                    minWidth: 0,
                }}
            >
                <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>{t("Payment Reference")}</span>
                <div style={{ maxWidth: "100%", overflowX: "auto" }}>
                    <MonoRef value={reference.value} />
                </div>
            </div>
        );
    };

    return () => (
        <CheckoutLayout>
            <div class="payer">
                <header class="payer-header">
                    <span class="payer-brand">
                        <img alt="" width={32} height={32} src={brandMark} />
                        {t("Payment Gateway")}
                    </span>
                    {providerInput.value && (
                        <PgProviderBadge
                            provider={providerInput.value}
                            variant="subtle"
                            showEnvironment={false}
                            showPlane={executionPlane.value === "SANDBOX"}
                            size="sm"
                        />
                    )}
                    <div style={{ display: "flex", alignItems: "center", gap: "2px", flexShrink: 0 }}>
                        <ThemeMenu />
                        <PgButton icon variant="text" size="small" aria-label={t("Help & Support")} onClick={() => (helpOpen.value = true)}>
                            <PgIcon icon="mdi-help-circle-outline" size={18} />
                        </PgButton>
                        <PgButton
                            variant="text"
                            size="small"
                            onClick={() => {
                                const next = adaptedLocale.current.value === "ar" ? "en" : "ar";
                                setLocale(next);
                            }}
                        >
                            {adaptedLocale.current.value === "ar" ? "English" : "العربية"}
                        </PgButton>
                    </div>
                </header>

                {loading.value ? (
                    <StateView loading={true} minHeight="320px" />
                ) : loadError.value ? (
                    <SurfaceCard>
                        <div style={{ display: "flex", flexDirection: "column", gap: "14px", alignItems: "center" }}>
                            <ThemedText type="defaultSemiBold" style={{ fontSize: "17px", color: "var(--pg-ink-primary)" }}>
                                {loadErrorTitle.value}
                            </ThemedText>
                            <PgAlert tone="danger" density="compact">
                                {loadError.value}
                            </PgAlert>
                            <PgButton variant="tonal" onClick={() => void loadSummary()}>
                                {t("Try again")}
                            </PgButton>
                        </div>
                    </SurfaceCard>
                ) : (
                    <>
                        {testMode.value && (
                            <div class="payer-test-ribbon" role="note">
                                <PgIcon icon="mdi-flask-outline" size={16} class="payer-test-ribbon__icon" />
                                <div class="payer-test-ribbon__copy">
                                    <strong>{t(serverTestModeNotice.value || TEST_MODE_NOTICE_KEY)}</strong>
                                </div>
                            </div>
                        )}
                        <div class="payer-grid">
                            <aside class="payer-summary" aria-label={t("Payment Summary")}>
                                <div class="payer-shop">
                                    {summary.value?.merchantLogoUrl && (
                                        <img
                                            width="44"
                                            height="44"
                                            alt=""
                                            referrerpolicy="no-referrer"
                                            src={summary.value.merchantLogoUrl}
                                            onError={(event: Event) => ((event.target as HTMLImageElement).hidden = true)}
                                        />
                                    )}
                                    <h1 dir="auto">{summary.value?.merchantTradeName}</h1>
                                </div>
                                {summary.value?.title && summary.value?.title !== summary.value?.description && (
                                    <strong dir="auto">{summary.value.title}</strong>
                                )}
                                {summary.value?.description && <p dir="auto">{summary.value.description}</p>}
                                <div class="payer-total">
                                    <span>
                                        {t(phase.value === "RECEIPT" ? "Amount paid" : variableFees.value ? "Amount before fees" : "Total payable")}
                                    </span>
                                    <bdi dir="ltr">
                                        {variableFees.value ? formatAmount(summary.value?.baseAmount, currency.value) : total.value || "—"}
                                    </bdi>
                                    {variableFees.value && <small>{t("Choose a method to see the final total.")}</small>}
                                </div>
                                {total.value &&
                                    !variableFees.value &&
                                    !resumedAction.value &&
                                    summary.value?.feeBearerMode !== "MERCHANT_ABSORBS" && (
                                        <DescriptionList ariaLabel={t("Amount Breakdown")} items={breakdownItems.value} />
                                    )}
                                {summary.value?.expiresAt && phase.value === "FORM" && (
                                    <small>
                                        {t("Expires At")} ·{" "}
                                        <bdi>
                                            {new Date(summary.value.expiresAt).toLocaleString(currentLocale.value, {
                                                dateStyle: "medium",
                                                timeStyle: "short",
                                            })}
                                        </bdi>
                                    </small>
                                )}
                            </aside>
                            <section class="payer-task" tabindex={-1} aria-label={t("Payment Status")}>
                                <span class="payer-announcement" role="status">
                                    {phase.value === "RECEIPT"
                                        ? t("Payment Complete")
                                        : phase.value === "ACTION" && clientAction.value?.kind === "SHOW_OTP_FORM"
                                          ? t("Enter Verification Code")
                                          : phase.value === "ERROR"
                                            ? t("Cannot process this payment")
                                            : ""}
                                </span>
                                {updatesDegraded.value && (phase.value === "ACTION" || phase.value === "CONFIRMING") && (
                                    <PgAlert tone="info" density="compact">
                                        {t("Live updates paused. Checking the payment status periodically.")}
                                    </PgAlert>
                                )}

                                {phase.value === "FORM" &&
                                    (uncertain.value ? (
                                        <div class="payer-stack" role="status">
                                            <PgAlert tone="warning">
                                                {t("Payment status is uncertain. Do not pay again. Contact support to check the result.")}
                                            </PgAlert>
                                            {loadAttemptId(linkKey.value) && (
                                                <PgButton onClick={() => void loadSummary()}>{t("Check status now")}</PgButton>
                                            )}
                                            <PgButton variant="tonal" onClick={() => (helpOpen.value = true)}>
                                                {t("Help & Support")}
                                            </PgButton>
                                        </div>
                                    ) : !total.value || !methods.value.length ? (
                                        <PgAlert tone="warning">
                                            {t(!total.value ? "The total is unavailable." : "No payment methods are available.")}
                                        </PgAlert>
                                    ) : (
                                        <div class="payer-stack">
                                            <RailCards
                                                rails={methods.value}
                                                selectedCode={selectedRail.value?.code ?? null}
                                                showProviderBadges={showRailProviderBadges.value}
                                                onSelect={selectRail}
                                            />
                                            {selectedRail.value &&
                                                (summary.value?.visibleRails.length ?? 0) > 1 &&
                                                (changing.value ? (
                                                    <div class="payer-change">
                                                        <p>{t("Changing method clears the details you entered.")}</p>
                                                        <PgButton
                                                            variant="text"
                                                            onClick={() => {
                                                                changing.value = false;
                                                                void guide(".payer-entry input, .payer-entry button", true);
                                                            }}
                                                        >
                                                            {t("Keep method")}
                                                        </PgButton>
                                                        <PgButton variant="tonal" onClick={changeRail}>
                                                            {t("Change payment method")}
                                                        </PgButton>
                                                    </div>
                                                ) : (
                                                    <PgButton variant="text" disabled={submitting.value} onClick={changeRail}>
                                                        {t("Change payment method")}
                                                    </PgButton>
                                                ))}
                                            {selectedRail.value && (
                                                <div class="payer-entry" inert={submitting.value || changing.value}>
                                                    <RailFieldForm
                                                        fields={selectedRail.value.fields ?? []}
                                                        values={formValues.value}
                                                        errors={formErrors.value}
                                                        onChange={(key, value) => {
                                                            if (formValues.value[key] !== value) {
                                                                clearIdempotencyKey("initiate", linkKey.value);
                                                            }
                                                            formValues.value[key] = value;
                                                            if (formErrors.value[key]) {
                                                                const next = { ...formErrors.value };
                                                                delete next[key];
                                                                formErrors.value = next;
                                                            }
                                                        }}
                                                    />

                                                    {actionError.value && (
                                                        <PgAlert tone="danger" density="compact">
                                                            {actionError.value}
                                                        </PgAlert>
                                                    )}

                                                    <PgButton
                                                        color="primary"
                                                        size="large"
                                                        block
                                                        loading={submitting.value}
                                                        disabled={submitting.value || changing.value}
                                                        onClick={() => void initiate()}
                                                    >
                                                        {t("Pay Now")} · <bdi dir="ltr">{total.value}</bdi>
                                                    </PgButton>

                                                    {/* Instructions are reference material: keep them below the
                                        decision so the total, methods and action own the fold. */}
                                                    <PerRailInstructionsBanner
                                                        rail={selectedRail.value}
                                                        locale={currentLocale.value}
                                                        onOpenHelp={() => (helpOpen.value = true)}
                                                    />
                                                </div>
                                            )}
                                        </div>
                                    ))}

                                {phase.value === "UNAVAILABLE" && unavailabilityCopy.value && (
                                    <div class="payer-status-card" role="status">
                                        <span class={`payer-status-icon payer-status-icon--${unavailabilityCopy.value.tone}`} aria-hidden="true">
                                            <PgIcon icon={unavailabilityCopy.value.icon} size={28} />
                                        </span>
                                        <ThemedText type="defaultSemiBold" style={{ fontSize: "19px", textAlign: "center" }}>
                                            {t(unavailabilityCopy.value.titleKey)}
                                        </ThemedText>
                                        <ThemedText style={{ fontSize: "14px", color: "var(--pg-ink-secondary)", textAlign: "center", maxWidth: "44ch" }}>
                                            {t(unavailabilityCopy.value.bodyKey)}
                                        </ThemedText>
                                        {unavailability.value?.reference && (
                                            <div class="payer-status-ref">
                                                <span>{t("Payment Reference")}</span>
                                                <MonoRef value={unavailability.value.reference} />
                                            </div>
                                        )}
                                        <div class="payer-status-actions">
                                            {unavailabilityCopy.value.canRefresh && (
                                                <PgButton color="primary" onClick={() => void loadSummary()}>
                                                    {t("Refresh status")}
                                                </PgButton>
                                            )}
                                            <PgButton variant="tonal" onClick={() => (helpOpen.value = true)}>
                                                {t("Help & Support")}
                                            </PgButton>
                                        </div>
                                    </div>
                                )}

                                {phase.value === "ACTION" && (
                                    <div style={{ display: "flex", flexDirection: "column", gap: "16px", minWidth: 0 }}>
                                        {remainingSeconds.value != null && (
                                            <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                                {t("Expires At")}: {Math.floor(remainingSeconds.value / 60)}:
                                                {String(remainingSeconds.value % 60).padStart(2, "0")}
                                            </ThemedText>
                                        )}
                                        {renderAction()}
                                        {renderReference()}
                                    </div>
                                )}

                                {phase.value === "CONFIRMING" && (
                                    <div
                                        style={{
                                            display: "flex",
                                            flexDirection: "column",
                                            gap: "16px",
                                            alignItems: "center",
                                            minWidth: 0,
                                        }}
                                    >
                                        <div class="payer-status-card" role="status">
                                            <PgSpinner indeterminate size={44} color="primary" width={4} />
                                            <ThemedText type="defaultSemiBold" style={{ fontSize: "18px", textAlign: "center" }}>
                                                {complianceHold.value ? t("Under compliance review") : t("Confirming your payment")}
                                            </ThemedText>
                                            <ThemedText style={{ fontSize: "14px", color: "var(--pg-ink-secondary)", textAlign: "center", maxWidth: "44ch" }}>
                                                {complianceHold.value
                                                    ? t("Your payment was captured and is being reviewed by our compliance team.")
                                                    : t("We're checking the result with your payment provider. There's no need to pay again — this page updates automatically.")}
                                            </ThemedText>
                                            {actionError.value && (
                                                <PgAlert tone="warning" density="compact">
                                                    {actionError.value}
                                                </PgAlert>
                                            )}
                                            <StatusBadge status={attemptStatus.value} />
                                            {renderReference()}
                                            <PgButton variant="tonal" onClick={refreshAttempt}>
                                                {t("Check status now")}
                                            </PgButton>
                                        </div>
                                    </div>
                                )}

                                {phase.value === "RECEIPT" && (
                                    <div
                                        style={{
                                            display: "flex",
                                            flexDirection: "column",
                                            gap: "14px",
                                            alignItems: "center",
                                            minWidth: 0,
                                        }}
                                    >
                                        <ThemedText type="defaultSemiBold" style={{ fontSize: "19px" }}>
                                            {t("Payment Receipt")}
                                        </ThemedText>
                                        <span class="payer-success" aria-hidden="true">
                                            ✓
                                        </span>
                                        <StatusBadge status="SUCCEEDED" label={t("Payment Complete")} />
                                        {total.value && (
                                            <bdi class="payer-paid" dir="ltr">
                                                {total.value}
                                            </bdi>
                                        )}
                                        {renderReference()}
                                        {attempt.value?.attemptId && (
                                            <PgButton
                                                color="primary"
                                                block
                                                loading={receipt.downloading.value}
                                                onClick={() => void receipt.download(linkKey.value, attempt.value!.attemptId, summary.value)}
                                            >
                                                {t("Download receipt (PDF)")}
                                            </PgButton>
                                        )}
                                        {summary.value?.redirectUrl &&
                                            isAllowedRedirect(summary.value.redirectUrl, summary.value.allowlistedRedirectHosts) && (
                                                <PgButton color="primary" onClick={() => window.location.assign(summary.value!.redirectUrl!)}>
                                                    {t("Return To Merchant")}
                                                </PgButton>
                                            )}
                                    </div>
                                )}

                                {phase.value === "ERROR" && (
                                    <div
                                        style={{
                                            display: "flex",
                                            flexDirection: "column",
                                            gap: "14px",
                                            alignItems: "center",
                                            minWidth: 0,
                                        }}
                                    >
                                        <ThemedText type="defaultSemiBold" style={{ fontSize: "18px" }}>
                                            {cancelledByPayer.value || attemptStatus.value === "CANCELLED"
                                                ? t("Payment Cancelled")
                                                : attemptStatus.value === "EXPIRED"
                                                  ? t("Payment Expired")
                                                  : attemptStatus.value === "REFUNDED"
                                                    ? t("Payment Refunded")
                                                    : attemptStatus.value === "PARTIALLY_REFUNDED"
                                                      ? t("Payment Partially Refunded")
                                                      : attemptStatus.value === "DISPUTED"
                                                        ? t("Payment Disputed")
                                                        : t("Payment Failed")}
                                        </ThemedText>
                                        {actionError.value ? (
                                            <PgAlert tone="danger" density="compact">
                                                {actionError.value}
                                            </PgAlert>
                                        ) : (
                                            <ThemedText style={{ fontSize: "14px", color: "var(--pg-ink-secondary)", textAlign: "center", maxWidth: "44ch" }}>
                                                {t(failureDetailKey.value)}
                                            </ThemedText>
                                        )}
                                        <div
                                            style={{
                                                display: "flex",
                                                flexDirection: "column",
                                                alignItems: "center",
                                                gap: "6px",
                                            }}
                                        >
                                            <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>{t("Payment Status")}</span>
                                            <StatusBadge status={attemptStatus.value} />
                                        </div>
                                        {["CANCELLED", "FAILED"].includes(attemptStatus.value) && (
                                            <PgButton variant="tonal" onClick={() => resetAttemptState()}>
                                                {t("Try Another Method")}
                                            </PgButton>
                                        )}
                                    </div>
                                )}
                            </section>
                        </div>
                        {sandboxEnabled.value && phase.value !== "UNAVAILABLE" && (
                            <SandboxCheckoutInspector
                                linkKey={linkKey.value}
                                linkAmount={quotedAmount.value ?? "0.0000"}
                                selectedRailCode={selectedRail.value?.code ?? null}
                                attemptId={attempt.value?.attemptId ?? null}
                                phase={phase.value}
                                providerSource={(providerInput.value as any)?.providerSource ?? undefined}
                                providerEnvironment={(providerInput.value as any)?.providerEnvironment ?? undefined}
                                providerFamily={(providerInput.value as any)?.family ?? undefined}
                                gatewayCode={selectedGatewayCode.value}
                                executionPlane={executionPlane.value}
                                allowlistedRedirectHosts={summary.value?.allowlistedRedirectHosts ?? []}
                                onAutoFillAccount={autoFillSandboxAccount}
                                onAutoConfirmOtp={(otp: string) => void confirmOtp(otp)}
                                onRefreshAttempt={refreshAttempt}
                            />
                        )}
                    </>
                )}

                <div class="payer-footer">
                    {t("Powered By")} · {t("Payment Gateway")}
                </div>
            </div>

            <CheckoutHelpDrawer
                open={helpOpen.value}
                onClose={() => (helpOpen.value = false)}
                summary={summary.value}
                selectedRail={selectedRail.value}
                attemptStatus={attemptStatus.value}
                reference={reference.value}
                locale={currentLocale.value}
            />
        </CheckoutLayout>
    );
});

export default PayPage;
