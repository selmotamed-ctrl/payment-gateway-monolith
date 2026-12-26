import { dc } from "@/utils/dc";
import { onBeforeUnmount, onMounted, ref } from "vue";
import {
  PgCard,
  PgList,
  PgListItem,
  PgListItemSubtitle,
  PgListItemTitle,
  PgStatusBadge,
  useLocale,
} from "@pg/ui";
import { streamUrl } from "@/utils/api";

export interface LiveEvent {
  type: string;
  at: string;
  payload: Record<string, any>;
}

export const LIVE_FEED_EVENTS = [
  "rail.request",
  "webhook.queued",
  "webhook.sent",
  "webhook.failed",
  "webhook.replayed",
  "webhook.dispute",
  "transaction.action",
  "transaction.updated",
  "scenario.updated",
  "scenario.reset",
  "credential.issued",
  "credential.rotated",
  "credential.revoked",
  "account.updated",
  "hosted.action",
  "statement.generated",
  "seeder.bulk",
] as const;

export const LiveTransactionFeed = dc(
  (props: { max?: number; compact?: boolean }, _expose, _ctx) => {
    const { t } = useLocale();
    const events = ref<LiveEvent[]>([]);
    const connected = ref(false);
    let source: EventSource | undefined;
    let reconnectTimer: ReturnType<typeof setTimeout> | undefined;
    let stopped = false;

    const push = (type: string, data: string) => {
      try {
        const parsed = JSON.parse(data) as LiveEvent;
        const payload = parsed.payload ?? (parsed as unknown as Record<string, any>);
        events.value = [{ type: parsed.type ?? type, at: parsed.at ?? new Date().toISOString(), payload }, ...events.value].slice(
          0,
          props.max ?? 50,
        );
      } catch {
        /* ignore malformed frames */
      }
    };

    const connect = async () => {
      if (stopped) return;
      let url: string;
      try {
        // The ticket is single-use, so every reconnect needs a fresh one.
        url = await streamUrl();
      } catch {
        if (!stopped) reconnectTimer = setTimeout(() => void connect(), 5_000);
        return;
      }
      if (stopped) return;
      const es = new EventSource(url);
      source = es;
      es.addEventListener("ready", () => {
        if (!stopped) connected.value = true;
      });
      es.onmessage = (event) => {
        if (!stopped) push("message", (event as MessageEvent).data);
      };
      for (const eventName of LIVE_FEED_EVENTS) {
        es.addEventListener(eventName, (event) => {
          if (!stopped) push(eventName, (event as MessageEvent).data);
        });
      }
      es.onerror = () => {
        connected.value = false;
        es.close();
        if (source === es) source = undefined;
        if (!stopped) reconnectTimer = setTimeout(() => void connect(), 3_000);
      };
    };

    onMounted(() => {
      void connect();
    });

    onBeforeUnmount(() => {
      stopped = true;
      connected.value = false;
      if (reconnectTimer) {
        clearTimeout(reconnectTimer);
        reconnectTimer = undefined;
      }
      if (source) {
        source.close();
        source = undefined;
      }
    });

    return () => (
      <PgCard
        title={t("Live wire feed")}
        subtitle={t("Server-Sent Events from the Fake Rails service")}
        noPadding
        v-slots={{
          headerActions: () => (
            <PgStatusBadge
              status={connected.value ? "CONNECTED" : "RECONNECTING"}
              label={connected.value ? t("Stream connected") : t("Reconnecting")}
              toneOverride={connected.value ? "success" : "warning"}
              showDot={false}
              size="sm"
            />
          ),
        }}
      >
        <PgList density="compact" style={{ maxHeight: props.compact ? "240px" : "420px", overflowY: "auto" }}>
          {events.value.length === 0 ? (
            <PgListItem>
              <PgListItemTitle>
                <span class="fr-muted">{t("Waiting for gateway calls…")}</span>
              </PgListItemTitle>
            </PgListItem>
          ) : null}
          {events.value.map((event, index) => (
            <PgListItem key={`${event.at}-${index}`}>
              <PgListItemTitle>
                <span class="fr-mono">
                  {event.payload?.method ?? event.type} {event.payload?.path ?? event.payload?.gatewayCode ?? ""}
                </span>
              </PgListItemTitle>
              <PgListItemSubtitle>
                <span class="fr-mono">
                  {event.payload?.gatewayCode ?? event.payload?.gateway_code ?? ""} · {event.payload?.status ?? event.payload?.state ?? ""} ·{" "}
                  {event.payload?.ourReference ?? event.payload?.transactionId ?? event.payload?.id ?? ""}
                </span>
              </PgListItemSubtitle>
            </PgListItem>
          ))}
        </PgList>
      </PgCard>
    );
  },
  { props: ["max", "compact"] },
);

export default LiveTransactionFeed;
