export type DeliveryTone = "success" | "warning" | "danger";

export interface DeliveryOutcome {
  tone: DeliveryTone;
  key: string;
  detail?: string;
}

/** Maps the delivery state returned by send-now/replay/fire into an honest toast. */
export const describeDeliveryState = (delivery: {
  state?: string | null;
  error?: string | null;
  response_status?: number | null;
} | null | undefined): DeliveryOutcome => {
  const state = String(delivery?.state ?? "").toUpperCase();
  if (state === "SENT") return { tone: "success", key: "Delivery sent" };
  if (state === "FAILED") {
    const detail =
      (delivery?.error && String(delivery.error)) ||
      (delivery?.response_status ? `HTTP ${delivery.response_status}` : undefined);
    return { tone: "danger", key: "Delivery failed", ...(detail ? { detail } : {}) };
  }
  if (state === "QUEUED") return { tone: "warning", key: "Delivery still queued" };
  return { tone: "warning", key: "Delivery state unknown", ...(state ? { detail: state } : {}) };
};
