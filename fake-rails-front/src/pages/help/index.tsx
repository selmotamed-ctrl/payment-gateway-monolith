import { dc } from "@/utils/dc";
import {
  PgAlert,
  PgButton,
  PgCard,
  PgDescriptionList,
  PgPageHeader,
  PgStatusBadge,
  PgText,
  useLocale,
} from "@pg/ui";
import PortalLayout from "@/layouts/portal";

const GLOSSARY = [
  { term: "Execution plane", description: "The isolated runtime namespace (SANDBOX or LIVE testing server) that owns mutable emulator data. The portal only displays and changes records for the plane it is connected to." },
  { term: "Emulated provider", description: "A Fake Rails provider implementation described by a versioned provider contract. It receives emulator credentials and test-account state and never connects to a real payment network." },
  { term: "Official provider", description: "A real provider's sandbox or production API configured through provider integrations. It is separate from the Fake Rails emulator and is never controlled by this portal." },
  { term: "Provider contract", description: "The generated specification for one provider: authentication profiles, endpoint catalogue, lifecycle, webhook signing, errors, testing personas, examples, OpenAPI and AsyncAPI." },
  { term: "Collection mode", description: "How the payer completes payment, such as OTP pull, QR display, push approval, pay code, deep link, redirect, embedded widget or hybrid." },
  { term: "Authentication profile", description: "How a provider API authenticates callers: API key, permanent token, token endpoint, request signature, basic auth or mutual TLS." },
  { term: "Magic input", description: "A deterministic test value (for example a specific OTP or phone suffix) that triggers a known failure mode regardless of the random scenario weights." },
  { term: "Scenario & chaos preset", description: "A per-rail configuration controlling failure probability, phase weights, failure-mode weights, latency and webhook anomalies. Presets apply a known baseline." },
  { term: "Webhook delivery", description: "A signed callback queued for a transaction webhook target. It can be normal, delayed, duplicated, out of order or tampered for negative testing." },
  { term: "Signature profile", description: "The algorithm, canonicalisation mode and signature header declared by a provider contract for inbound webhooks." },
  { term: "Clearing pool", description: "The aggregated settlement position per gateway and currency, including pending settlement, settled totals and accumulated gateway fees." },
  { term: "Settlement statement", description: "A provider-side CSV, JSON or XLSX file of settled transactions generated for a gateway and date window, optionally with controlled anomalies." },
  { term: "Hosted session", description: "The public redirect checkout page payload with a single-use action token. The tester helper exposes active attempt secrets for sandbox testing." },
  { term: "Redacted wire log", description: "The stored request and response exchange for a provider step. The service redacts secrets and sensitive fields before returning it to the portal." },
  { term: "Idempotency key", description: "The request key that identifies a retried provider operation so duplicate requests cannot create a second side effect." },
  { term: "Finite state machine (FSM)", description: "The lifecycle rules that decide which actions are legal for a transaction state. Manual actions are validated server-side and return a conflict when invalid." },
];

const PRESETS = [
  { preset: "healthy", description: "Default behaviour with no scripted failures, normal latency and magic inputs enabled." },
  { preset: "clean", description: "Deterministic fast success with zero latency and magic inputs bypassed." },
  { preset: "flaky", description: "Intermittent failures (25%) distributed across phases and failure-mode weights." },
  { preset: "timeout_on_confirm", description: "Every confirmation hangs above the step TTL and resolves as a timeout or unknown outcome." },
  { preset: "outage", description: "Rail disabled: every provider request returns an outage error." },
];

const TROUBLESHOOTING = [
  { problem: "Invalid username or password", fix: "Check the tester credentials configured for this Fake Rails service and try again." },
  { problem: "Too many failed attempts. Try again later.", fix: "The login throttle locked this username or address after repeated failures. Wait for the lockout window to expire." },
  { problem: "Your session has expired. Sign in again.", fix: "The tester session expired or was revoked. Sign in again to obtain a fresh token." },
  { problem: "This action is not allowed in the transaction's current state.", fix: "Refresh the transaction and use only the actions shown for its current status. Terminal transactions cannot be confirmed or cancelled again." },
  { problem: "Account not found.", fix: "Refresh the accounts list; merchant-scoped copies can be reset. Shared presets are recreated by the reset action." },
  { problem: "Unknown provider.", fix: "Choose a provider code from the live provider catalogue on the Providers & docs page." },
];

const HelpPage = dc(() => {
  const { t } = useLocale();
  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Help & glossary")}
        subtitle={t("How the Fake Rails tester console works, what each section does and the vocabulary behind the emulator.")}
        v-slots={{
          actions: () => (<PgButton variant="outlined" size="sm" to="/providers" prependIcon="mdi-web">
              {t("Open provider docs")}
            </PgButton>
          ),
        }}
      />
      <div class="fr-page-section">
        <PgAlert tone="info" title={t("Emulated providers only")}>
          {t("This portal and the Fake Rails control plane are never used by Live production providers. Provider credentials, accounts, scenarios, statements and webhooks shown here belong to the emulated provider plane (or an explicitly attested testing-server Live emulator plane).")}
        </PgAlert>

        <PgCard title={t("Quick start")} subtitle={t("A typical tester workflow in this console.")}>
          <ol style={{ margin: 0, paddingInlineStart: "20px", lineHeight: 1.75, color: "var(--pg-ink-secondary)" }}>
            <li>{t("Read the provider contract on Providers & docs to learn authentication, endpoints, collection modes and webhook signing.")}</li>
            <li>{t("Issue a provider credential for the simulated merchant you are testing, then copy the one-time secret.")}</li>
            <li>{t("Create or inspect test accounts, balances, daily limits and OTPs on Accounts & clearing.")}</li>
            <li>{t("Generate provider traffic through a checkout or provider API, then inspect transactions and redacted wire logs.")}</li>
            <li>{t("Use Scenarios & chaos to inject deterministic failures, latency, duplicates or webhook signature corruption.")}</li>
            <li>{t("Replay, tamper or compose webhooks, generate settlement statements and verify health on Diagnostics & health.")}</li>
          </ol>
          <div class="fr-pill-row" style={{ marginTop: "14px" }}>
            <PgButton size="sm" variant="outlined" to="/providers">{t("Providers & docs")}</PgButton>
            <PgButton size="sm" variant="outlined" to="/merchants">{t("Merchants & credentials")}</PgButton>
            <PgButton size="sm" variant="outlined" to="/accounts">{t("Accounts & clearing")}</PgButton>
            <PgButton size="sm" variant="outlined" to="/scenarios">{t("Scenarios & chaos")}</PgButton>
            <PgButton size="sm" variant="outlined" to="/webhooks">{t("Webhooks")}</PgButton>
            <PgButton size="sm" variant="outlined" to="/statements">{t("Statements")}</PgButton>
            <PgButton size="sm" variant="outlined" to="/diagnostics">{t("Diagnostics & health")}</PgButton>
          </div>
        </PgCard>

        <PgCard title={t("Emulator vs official provider isolation")}>
          <div class="fr-page-section">
            <div class="fr-pill-row">
              <PgStatusBadge status="EMULATED" label={t("Fake Rails emulator")} toneOverride="warning" showDot={false} />
              <PgStatusBadge status="OFFICIAL" label={t("Official provider sandbox or production")} toneOverride="info" showDot={false} />
              <PgStatusBadge status="SANDBOX" label={t("Isolated execution plane")} toneOverride="warning" showDot={false} />
            </div>
            <PgText class="fr-secondary">
              {t("Provider contracts describe emulated providers. Emulator credentials are scoped to a provider, simulated merchant and execution plane; they cannot be used against Live production providers. Official provider sandboxes are configured through provider integrations and call the real provider API, so they do not appear under Fake Rails accounts or clearing.")}
            </PgText>
            <PgText class="fr-secondary">
              {t("The Sandbox execution plane has its own core database, state and Fake Rails namespace. Reset actions are plane-scoped: they never delete Live records or another plane's fixtures.")}
            </PgText>
          </div>
        </PgCard>

        <PgCard title={t("Glossary")}>
          <div class="fr-grid">
            {GLOSSARY.map((entry) => (
              <div key={entry.term} class="fr-scenario-block">
                <strong>{t(entry.term)}</strong>
                <PgText type="caption" class="fr-secondary">{t(entry.description)}</PgText>
              </div>
            ))}
          </div>
        </PgCard>

        <PgCard title={t("Chaos presets reference")} subtitle={t("Preset names used on the Scenarios & chaos page and their expected behaviour.")}>
          <PgDescriptionList
            items={PRESETS.map((item) => ({ label: item.preset, value: t(item.description) })) as any}
          />
        </PgCard>

        <div class="fr-grid fr-grid--wide">
          <PgCard title={t("Security & safety notes")}>
            <ul style={{ margin: 0, paddingInlineStart: "20px", lineHeight: 1.75, color: "var(--pg-ink-secondary)" }}>
              <li>{t("Provider secrets and bearer tokens are shown once at issue or rotation and stored only as keyed hashes.")}</li>
              <li>{t("Wire logs and audit payloads are redacted by the service before reaching the portal.")}</li>
              <li>{t("Tampered signatures, dropped webhooks and manual approvals are deliberate tester features; never use this portal as a real payment page.")}</li>
              <li>{t("Hosted checkout pages are public by design for payer simulation and use single-use action tokens.")}</li>
              <li>{t("Scenarios, accounts and clearing entries are namespaced by execution plane.")}</li>
            </ul>
          </PgCard>
          <PgCard title={t("Documentation & SDK")}>
            <div class="fr-page-section">
              <PgText class="fr-secondary">
                {t("Provider manuals are generated from provider-contracts manifests and served inside this portal. Each provider includes authentication, endpoints, lifecycle, webhooks, errors, testing, reconciliation, examples, changelog, OpenAPI and AsyncAPI.")}
              </PgText>
              <div class="fr-pill-row">
                <PgButton size="sm" variant="outlined" to="/providers" prependIcon="mdi-book-open-page-variant-outline">
                  {t("Browse provider docs")}
                </PgButton>
                <PgButton size="sm" variant="outlined" href="/provider-docs/INDEX.md" target="_blank" prependIcon="mdi-file-document-outline">
                  {t("Open provider contracts index")}
                </PgButton>
                <PgButton size="sm" variant="outlined" href="/sdk/moamalat-lightbox.js" target="_blank" prependIcon="mdi-code-json">
                  {t("Moamalat Lightbox SDK")}
                </PgButton>
                <PgButton size="sm" variant="outlined" href="/sdk/mpgs-session.js" target="_blank" prependIcon="mdi-code-json">
                  {t("MPGS Hosted Session SDK")}
                </PgButton>
              </div>
            </div>
          </PgCard>
        </div>

        <PgCard title={t("Troubleshooting")} subtitle={t("Common messages and what to do next.")}>
          <PgDescriptionList
            items={TROUBLESHOOTING.map((item) => ({ label: t(item.problem), value: t(item.fix) })) as any}
          />
        </PgCard>
      </div>
    </PortalLayout>
  );
});

export default HelpPage;
