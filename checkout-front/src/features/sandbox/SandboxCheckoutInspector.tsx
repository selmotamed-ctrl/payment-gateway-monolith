import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgButton, PgChoice, PgChip, PgDivider, PgAutocomplete, PgTextField, PgProviderBadge} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { isAllowedRedirect } from "@/utils/redirect";
import { safeDeepLink } from "@/utils/security/deepLink";
import {MonoRef, StatusBadge, SurfaceCard} from "@pg/ui";
import type {
  SandboxAccountItem,
  SandboxActiveSecrets,
  SandboxInspectorPayload,
} from "@/components/renderers/types";

export interface SandboxCheckoutInspectorProps {
  linkKey: string;
  linkAmount: string;
  selectedRailCode: string | null;
  attemptId: string | null;
  phase: string;
  providerSource?: string;
  providerEnvironment?: string;
  providerFamily?: string;
  gatewayCode?: string | null;
  executionPlane?: string;
  allowlistedRedirectHosts?: string[];
  onAutoFillAccount: (account: SandboxAccountItem) => void;
  onAutoConfirmOtp: (otp: string) => void;
  onRefreshAttempt: () => void;
}

/**
 * The Sandbox Test Assistant.
 *
 * Only rendered on a Sandbox (`sbx_`) checkout. It reveals the generated
 * test-customer accounts and their live balances, lets the tester change a
 * balance or freeze an account without reloading the checkout, shows the
 * current OTP challenge, and can simulate a mobile-app push/QR decision.
 * Nothing here exists on a Live checkout.
 */
export const SandboxCheckoutInspector = dc<SandboxCheckoutInspectorProps, {}>((props) => {
  const { t } = useLocale();
  const expanded = ref(true);
  const activeTab = ref<"ACCOUNTS" | "SECRETS">("ACCOUNTS");
  const accounts = ref<SandboxAccountItem[]>([]);
  const activeSecrets = ref<SandboxActiveSecrets | null>(null);
  const unavailable = ref<string | null>(null);
  const loading = ref(false);
  const busyAction = ref<string | null>(null);
  const customBalance = ref("");
  const selectedAccountId = ref<string | null>(null);
  const error = ref<string | null>(null);
  const movements = ref<Array<Record<string, unknown>>>([]);
  const movementsFor = ref<string | null>(null);
  const createOpen = ref(false);
  const creating = ref(false);
  const createForm = ref({
    instrumentType: "CARD",
    identifier: "",
    holderName: "",
    secretPin: "123",
    expiry: "12/28",
    availableBalanceLyd: "5000.0000",
    dailyLimitLyd: "10000.0000",
    staticOtp: "",
  });

  let timer: number | null = null;

  const loadAccounts = async () => {
    if (!props.linkKey) return;
    loading.value = true;
    try {
      const response = await api.get(urlsMap.sandboxAccounts(props.linkKey, props.selectedRailCode));
      const payload = response.data?.data ?? response.data ?? {};
      accounts.value = (payload.accounts ?? []) as SandboxAccountItem[];
      unavailable.value = null;
      if (!selectedAccountId.value && accounts.value.length > 0) {
        selectedAccountId.value = accounts.value[0]!.id;
      }
    } catch (error) {
      unavailable.value = error instanceof Error ? error.message : String(error);
    } finally {
      loading.value = false;
    }
  };

  const loadInspector = async () => {
    if (!props.linkKey || !props.attemptId) return;
    try {
      const response = await api.get(urlsMap.sandboxInspector(props.linkKey, props.attemptId));
      const payload = (response.data?.data ?? response.data ?? {}) as SandboxInspectorPayload;
      activeSecrets.value = payload.activeAttemptSecrets ?? null;
      if (Array.isArray(payload.railAccounts) && payload.railAccounts.length > 0) {
        accounts.value = payload.railAccounts;
      }
      unavailable.value = payload.unavailable ?? null;
      if (payload.activeAttemptSecrets?.expectedOtp && props.phase === "ACTION") {
        activeTab.value = "SECRETS";
      }
    } catch {
      // The inspector is advisory; a transient failure must never break the payment.
    }
  };

  const stopPolling = () => {
    if (timer !== null) {
      window.clearInterval(timer);
      timer = null;
    }
  };

  const startPolling = () => {
    stopPolling();
    timer = window.setInterval(() => {
      if (["ACTION", "CONFIRMING"].includes(props.phase)) {
        void loadInspector();
      }
    }, 2500);
  };

  watch(
    () => [props.linkKey, props.selectedRailCode],
    () => {
      void loadAccounts();
    },
    { immediate: true },
  );

  watch(
    () => [props.attemptId, props.phase],
    () => {
      if (props.attemptId) {
        void loadInspector();
        startPolling();
      } else {
        stopPolling();
        activeSecrets.value = null;
      }
    },
    { immediate: true },
  );

  onBeforeUnmount(stopPolling);

  const filteredAccounts = computed(() =>
    props.selectedRailCode
      ? accounts.value.filter((account) => account.railCode === props.selectedRailCode)
      : accounts.value,
  );

  const selectedAccount = computed(
    () => filteredAccounts.value.find((account) => account.id === selectedAccountId.value) ?? filteredAccounts.value[0] ?? null,
  );
  const safeDeepLinkUrl = computed(() => safeDeepLink(activeSecrets.value?.deepLinkUrl));
  const safeRedirectUrl = computed(() => {
    const raw = activeSecrets.value?.redirectUrl;
    return typeof raw === "string" && isAllowedRedirect(raw, props.allowlistedRedirectHosts) ? raw.trim() : null;
  });

  const patchAccount = async (accountId: string, payload: Record<string, unknown>) => {
    busyAction.value = accountId;
    error.value = null;
    try {
      await api.patch(urlsMap.sandboxAccount(props.linkKey, accountId), payload);
      await loadAccounts();
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
    } finally {
      busyAction.value = null;
    }
  };

  const loadMovements = async (accountId: string) => {
    movementsFor.value = movementsFor.value === accountId ? null : accountId;
    if (!movementsFor.value) return;
    busyAction.value = `movements:${accountId}`;
    error.value = null;
    try {
      const response = await api.get(urlsMap.sandboxAccountMovements(props.linkKey, accountId));
      const payload = response.data?.data ?? response.data ?? {};
      movements.value = (payload.movements ?? []) as Array<Record<string, unknown>>;
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
      movements.value = [];
    } finally {
      busyAction.value = null;
    }
  };

  const createAccount = async () => {
    const rail = filteredAccounts.value[0]?.railCode ?? props.selectedRailCode;
    if (!rail) {
      error.value = t("Select a rail first");
      return;
    }
    const gatewayCode = filteredAccounts.value[0]?.gatewayCode ?? props.gatewayCode ?? "";
    if (!gatewayCode) {
      error.value = t("Select a rail first");
      return;
    }
    creating.value = true;
    error.value = null;
    try {
      await api.post(urlsMap.sandboxAccounts(props.linkKey), {
        railCode: rail,
        gatewayCode,
        instrumentType: createForm.value.instrumentType,
        identifier: createForm.value.identifier,
        holderName: createForm.value.holderName,
        secretPin: createForm.value.secretPin,
        expiry: createForm.value.expiry,
        availableBalanceLyd: createForm.value.availableBalanceLyd,
        dailyLimitLyd: createForm.value.dailyLimitLyd,
        staticOtp: createForm.value.staticOtp || undefined,
      });
      createOpen.value = false;
      createForm.value.identifier = "";
      createForm.value.holderName = "";
      await loadAccounts();
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
    } finally {
      creating.value = false;
    }
  };

  const applyCustomBalance = async () => {
    const account = selectedAccount.value;
    if (!account || customBalance.value.trim().length === 0) return;
    await patchAccount(account.id, { availableBalanceLyd: customBalance.value.trim() });
    customBalance.value = "";
  };

  const triggerSimulate = async (action: string) => {
    if (!props.attemptId) return;
    busyAction.value = action;
    error.value = null;
    try {
      await api.post(urlsMap.sandboxSimulate(props.linkKey, props.attemptId), { action });
      props.onRefreshAttempt();
      await loadInspector();
    } catch (cause) {
      error.value = cause instanceof Error ? cause.message : String(cause);
    } finally {
      busyAction.value = null;
    }
  };

  return () => (
    <SurfaceCard
      class="mt-4"
      style={{ border: "2px solid var(--pg-status-warning-border)", background: "var(--pg-status-warning-bg)" }}
    >
      <div class="d-flex justify-space-between align-center pa-3 flex-wrap ga-2">
        <div class="d-flex align-center ga-2 flex-wrap">
          <PgChip color="warning" size="small" variant="flat">
            {t("Test helper")}
          </PgChip>
          {props.providerSource || props.providerEnvironment || props.executionPlane ? (
            <PgProviderBadge
              providerSource={props.providerSource}
              providerEnvironment={props.providerEnvironment}
              executionPlane={props.executionPlane}
              showEnvironment={true}
              showPlane={true}
              size="sm"
            />
          ) : null}
          <strong class="text-body-2">
            {props.providerFamily ? `${props.providerFamily} — ` : ""}
            {t("Fake Rails Secret & Account Balance Inspector")}
          </strong>
        </div>
        <div class="d-flex ga-2">
          <PgButton
            size="small"
            variant={activeTab.value === "ACCOUNTS" ? "tonal" : "text"}
            onClick={() => {
              activeTab.value = "ACCOUNTS";
            }}
          >
            {t("Test Accounts")} ({filteredAccounts.value.length})
          </PgButton>
          <PgButton
            size="small"
            color="warning"
            variant={activeTab.value === "SECRETS" ? "flat" : "text"}
            onClick={() => {
              activeTab.value = "SECRETS";
            }}
          >
            {t("Live OTP & Simulator")}
          </PgButton>
          <PgButton
            size="small"
            icon={expanded.value ? "mdi-chevron-down" : "mdi-chevron-up"}
            variant="text"
            aria-label={t("Toggle sandbox test helper")}
            onClick={() => {
              expanded.value = !expanded.value;
            }}
          />
        </div>
      </div>

      {expanded.value ? (
        <div class="pa-3 pt-0">
          <PgDivider class="mb-3" />
          {unavailable.value ? (
            <PgAlert tone="warning" density="compact" class="mb-3">
              {t("Fake Rails is not reachable")}: {unavailable.value}
            </PgAlert>
          ) : null}
          {error.value ? (
            <PgAlert tone="danger" density="compact" class="mb-3">
              {error.value}
            </PgAlert>
          ) : null}

          {activeTab.value === "SECRETS" ? (
            <div class="d-flex flex-column ga-3">
              <PgAlert tone="warning" density="compact">
                <div class="d-flex justify-space-between align-center flex-wrap ga-2">
                  <div>
                    <div class="text-caption">{t("Live generated OTP / confirmation secret for this attempt")}</div>
                    <div class="text-h6 font-weight-bold pg-mono">
                      {activeSecrets.value?.expectedOtp ?? t("N/A (async push / redirect mode)")}
                    </div>
                  </div>
                  {activeSecrets.value?.expectedOtp ? (
                    <div class="d-flex ga-2 flex-wrap">
                      <PgButton
                        color="success"
                        size="small"
                        prepend-icon="mdi-check-decagram"
                        onClick={() => props.onAutoConfirmOtp(activeSecrets.value!.expectedOtp!)}
                      >
                        {t("Auto-fill & confirm OTP")} ({activeSecrets.value.expectedOtp})
                      </PgButton>
                      <PgButton
                        color="error"
                        size="small"
                        variant="outlined"
                        onClick={() => props.onAutoConfirmOtp("000000")}
                      >
                        {t("Test wrong OTP (000000)")}
                      </PgButton>
                    </div>
                  ) : null}
                </div>
              </PgAlert>

              {activeSecrets.value?.boundAccountIdentifier ? (
                <div
                  class="d-flex justify-space-between align-center flex-wrap text-body-2 pa-2 rounded ga-2"
                  style={{ background: "var(--pg-bg-surface-subtle)" }}
                >
                  <span>
                    {t("Payer account")}: <MonoRef value={activeSecrets.value.boundAccountIdentifier} />
                  </span>
                  <span>
                    {t("Held")}: <strong>{activeSecrets.value.heldAmountLyd ?? "0.0000"} LYD</strong>
                  </span>
                  <span>
                    {t("Remaining available")}:{" "}
                    <strong>{activeSecrets.value.boundAccountBalanceAfterHoldLyd ?? "-"} LYD</strong>
                  </span>
                </div>
              ) : null}

              {activeSecrets.value?.expectedOtp ? (
                <div class="text-caption text-medium-emphasis">
                  {t("OTP expires at")}: {activeSecrets.value.expiresAt ?? t("Unknown")}
                </div>
              ) : null}
              {activeSecrets.value?.qrPayload ? (
                <div class="text-caption">
                  {t("QR payload")}: <code class="pg-mono">{activeSecrets.value.qrPayload}</code>
                </div>
              ) : null}
              {activeSecrets.value?.deepLinkUrl ? (
                <div class="text-caption">
                  {t("Deep link")}:{" "}
                  {safeDeepLinkUrl.value ? (
                    <a href={safeDeepLinkUrl.value} target="_blank" rel="noopener noreferrer">
                      {safeDeepLinkUrl.value}
                    </a>
                  ) : (
                    <span class="pg-mono">{activeSecrets.value.deepLinkUrl}</span>
                  )}
                </div>
              ) : null}
              {activeSecrets.value?.redirectUrl ? (
                <div class="text-caption">
                  {t("Redirect")}:{" "}
                  {safeRedirectUrl.value ? (
                    <a href={safeRedirectUrl.value} target="_blank" rel="noopener noreferrer">
                      {safeRedirectUrl.value}
                    </a>
                  ) : (
                    <span class="pg-mono">{activeSecrets.value.redirectUrl}</span>
                  )}
                </div>
              ) : null}
              {activeSecrets.value?.recentWireEvents?.length ? (
                <div class="d-flex flex-column ga-1">
                  <div class="text-caption font-weight-medium mb-1">{t("Recent gateway calls")}</div>
                  {activeSecrets.value.recentWireEvents.slice(0, 6).map((event, index) => (
                    <div key={index} class="text-caption pg-mono">
                      {event.phase} · {event.status ?? "-"} · {event.fault ?? "ok"} · {event.durationMs ?? 0} ms
                    </div>
                  ))}
                </div>
              ) : null}
              {activeSecrets.value?.canSimulateMobilePushOrQrApproval ? (
                <div class="d-flex flex-wrap ga-2 align-center">
                  <span class="text-caption font-weight-medium">{t("Simulate the customer mobile banking app")}:</span>
                  <PgButton
                    color="success"
                    size="small"
                    loading={busyAction.value === "APPROVE_PUSH_OR_QR"}
                    onClick={() => void triggerSimulate("APPROVE_PUSH_OR_QR")}
                  >
                    {t("Approve push / scan QR")} ({props.linkAmount} LYD)
                  </PgButton>
                  <PgButton
                    color="error"
                    size="small"
                    variant="outlined"
                    loading={busyAction.value === "DECLINE_PUSH_OR_QR"}
                    onClick={() => void triggerSimulate("DECLINE_PUSH_OR_QR")}
                  >
                    {t("Reject on customer phone")}
                  </PgButton>
                  <PgButton
                    color="warning"
                    size="small"
                    variant="outlined"
                    loading={busyAction.value === "APPROVE_WITH_VARIANCE"}
                    onClick={() => void triggerSimulate("APPROVE_WITH_VARIANCE")}
                  >
                    {t("Approve with +0.0500 LYD mismatch")}
                  </PgButton>
                  <PgButton
                    size="small"
                    variant="text"
                    loading={busyAction.value === "REPLAY_DUPLICATE_WEBHOOK"}
                    onClick={() => void triggerSimulate("REPLAY_DUPLICATE_WEBHOOK")}
                  >
                    {t("Replay duplicate webhook")}
                  </PgButton>
                  <PgButton
                    size="small"
                    variant="text"
                    color="warning"
                    loading={busyAction.value === "FIRE_TAMPERED_WEBHOOK"}
                    onClick={() => void triggerSimulate("FIRE_TAMPERED_WEBHOOK")}
                  >
                    {t("Fire tampered webhook")}
                  </PgButton>
                </div>
              ) : (
                <div class="text-caption text-medium-emphasis">
                  {props.attemptId
                    ? t("Start a payment to reveal the OTP challenge and push/QR simulator.")
                    : t("No active attempt yet.")}
                </div>
              )}
            </div>
          ) : (
            <div class="d-flex flex-column ga-2">
              <div class="d-flex justify-space-between align-center flex-wrap ga-2 mb-1">
                <div class="text-caption text-medium-emphasis">
                  {t("Click Use account to auto-fill the checkout form, or change a balance before paying")}:
                </div>
                <PgButton size="x-small" variant="tonal" onClick={() => (createOpen.value = !createOpen.value)}>
                  {createOpen.value ? t("Close new account") : t("New test account")}
                </PgButton>
              </div>
              {createOpen.value ? (
                <div class="d-flex flex-column ga-2 pa-2 rounded" style={{ border: "1px dashed var(--pg-border-default)" }}>
                  <div class="d-flex ga-2 flex-wrap">
                    <PgAutocomplete
                      density="compact"
                      variant="outlined"
                      hide-details
                      style={{ maxWidth: "150px" }}
                      items={["CARD", "MOBILE_WALLET", "BANK_ACCOUNT", "VOUCHER"]}
                      label={t("Instrument")}
                      modelValue={createForm.value.instrumentType}
                      onUpdate:modelValue={(value: string) => (createForm.value.instrumentType = value)}
                    />
                    <PgTextField density="compact" variant="outlined" hide-details style={{ maxWidth: "180px" }} label={t("Identifier")} modelValue={createForm.value.identifier} onUpdate:modelValue={(value: string) => (createForm.value.identifier = value)} />
                    <PgTextField density="compact" variant="outlined" hide-details style={{ maxWidth: "180px" }} label={t("Holder")} modelValue={createForm.value.holderName} onUpdate:modelValue={(value: string) => (createForm.value.holderName = value)} />
                    <PgTextField density="compact" variant="outlined" hide-details style={{ maxWidth: "100px" }} label={t("PIN/CVV")} modelValue={createForm.value.secretPin} onUpdate:modelValue={(value: string) => (createForm.value.secretPin = value)} />
                    <PgTextField density="compact" variant="outlined" hide-details style={{ maxWidth: "110px" }} label={t("Balance")} modelValue={createForm.value.availableBalanceLyd} onUpdate:modelValue={(value: string) => (createForm.value.availableBalanceLyd = value)} />
                    <PgTextField density="compact" variant="outlined" hide-details style={{ maxWidth: "110px" }} label={t("Daily limit")} modelValue={createForm.value.dailyLimitLyd} onUpdate:modelValue={(value: string) => (createForm.value.dailyLimitLyd = value)} />
                    <PgTextField density="compact" variant="outlined" hide-details style={{ maxWidth: "90px" }} label={t("OTP")} modelValue={createForm.value.staticOtp} onUpdate:modelValue={(value: string) => (createForm.value.staticOtp = value)} />
                    <PgButton size="small" color="primary" loading={creating.value} onClick={() => void createAccount()}>{t("Create")}</PgButton>
                  </div>
                </div>
              ) : null}
              {loading.value && filteredAccounts.value.length === 0 ? (
                <div class="text-caption">{t("Loading test accounts")}…</div>
              ) : null}
              {filteredAccounts.value.map((account) => (
                <div
                  key={account.id}
                  class={`d-flex flex-wrap justify-space-between align-center pa-2 rounded ga-2 ${
                    selectedAccountId.value === account.id ? "border" : ""
                  }`}
                  style={{ border: "1px solid var(--pg-border-subtle)" }}
                >
                  <div>
                    <div class="d-flex align-center ga-2 flex-wrap">
                      <PgChoice
                        type="radio"
                        name="sandbox-account"
                        checked={selectedAccountId.value === account.id}
                        state={selectedAccountId.value === account.id ? "selected" : ""}
                        ariaLabel={`${t("Select")} ${account.identifier}`}
                        onChange={() => {
                          selectedAccountId.value = account.id;
                        }}
                        label={account.identifier}
                      />
                      <MonoRef value={account.identifier} />
                      <StatusBadge status={account.status} />
                      <span class="text-caption">
                        {t("PIN/CVV")}: <code>{account.secretPin}</code>
                      </span>
                      {account.expiry ? (
                        <span class="text-caption">
                          {t("Exp")}: <code>{account.expiry}</code>
                        </span>
                      ) : null}
                    </div>
                    <div class="text-caption text-medium-emphasis">{account.holderName}</div>
                    <div class="text-caption">
                      {t("Available")}: <strong>{account.availableBalanceLyd} LYD</strong> · {t("Held")}:{" "}
                      <strong>{account.reservedBalanceLyd} LYD</strong> · {t("Daily")}:{" "}
                      <strong>
                        {account.dailySpentLyd} / {account.dailyLimitLyd} LYD
                      </strong>
                    </div>
                  </div>
                  <div class="d-flex align-center ga-1 flex-wrap">
                    <PgButton
                      size="x-small"
                      color="primary"
                      variant="flat"
                      onClick={() => {
                        selectedAccountId.value = account.id;
                        props.onAutoFillAccount(account);
                      }}
                    >
                      {t("Use account")}
                    </PgButton>
                    <PgButton
                      size="x-small"
                      variant="text"
                      loading={busyAction.value === `movements:${account.id}`}
                      onClick={() => void loadMovements(account.id)}
                    >
                      {t("Movements")}
                    </PgButton>
                    <PgButton
                      size="x-small"
                      variant="outlined"
                      loading={busyAction.value === account.id}
                      onClick={() => void patchAccount(account.id, { quickPreset: "SET_ZERO" })}
                    >
                      {t("Set 0 (insufficient)")}
                    </PgButton>
                    <PgButton
                      size="x-small"
                      variant="outlined"
                      loading={busyAction.value === account.id}
                      onClick={() =>
                        void patchAccount(account.id, {
                          quickPreset: "SET_LINK_AMOUNT",
                          linkAmountLyd: props.linkAmount,
                        })
                      }
                    >
                      {t("Set exact")} ({props.linkAmount})
                    </PgButton>
                    <PgButton
                      size="x-small"
                      variant="outlined"
                      loading={busyAction.value === account.id}
                      onClick={() => void patchAccount(account.id, { quickPreset: "TOP_UP_5000" })}
                    >
                      {t("+5,000 LYD")}
                    </PgButton>
                    <PgButton
                      size="x-small"
                      color={account.status === "ACTIVE" ? "error" : "success"}
                      variant="text"
                      loading={busyAction.value === account.id}
                      onClick={() =>
                        void patchAccount(account.id, {
                          status: account.status === "ACTIVE" ? "FROZEN" : "ACTIVE",
                        })
                      }
                    >
                      {account.status === "ACTIVE" ? t("Freeze") : t("Unfreeze")}
                    </PgButton>
                  </div>
                </div>
              ))}

              {movementsFor.value ? (
                <div class="pa-2 rounded" style={{ border: "1px solid var(--pg-border-subtle)" }}>
                  <div class="text-caption font-weight-medium mb-1">{t("Account movements")}</div>
                  {movements.value.length === 0 ? (
                    <div class="text-caption text-medium-emphasis">{t("No movements yet.")}</div>
                  ) : (
                    movements.value.slice(0, 20).map((movement, index) => (
                      <div key={index} class="text-caption pg-mono">
                        {String(movement.direction ?? "")} · {String(movement.amount_lyd ?? "")} LYD · {String(movement.reason ?? "")}
                      </div>
                    ))
                  )}
                </div>
              ) : null}
              {selectedAccount.value ? (
                <div class="d-flex align-center ga-2 flex-wrap mt-2">
                  <PgTextField
                    density="compact"
                    variant="outlined"
                    hide-details
                    style={{ maxWidth: "180px" }}
                    label={t("Exact balance (LYD)")}
                    modelValue={customBalance.value}
                    onUpdate:modelValue={(value: string) => {
                      customBalance.value = value;
                    }}
                  />
                  <PgButton size="small" variant="tonal" onClick={() => void applyCustomBalance()}>
                    {t("Apply balance")}
                  </PgButton>
                </div>
              ) : null}
            </div>
          )}
        </div>
      ) : null}
    </SurfaceCard>
  );
});
