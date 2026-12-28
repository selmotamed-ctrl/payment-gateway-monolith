import { generateIdempotencyKey } from "./idempotency";

// One identity per document, never sessionStorage (duplicating a tab copies it).
export function trackCheckoutWindow(url: string, canClose: () => boolean, target: Window = window) {
    const idempotencyKey = generateIdempotencyKey();
    const notify = (windowEvent: "OPEN" | "CLOSE") => {
        void fetch(url, {
            method: "POST",
            keepalive: true,
            headers: { "Content-Type": "application/json", "X-Client-Channel": "checkout" },
            body: JSON.stringify({ windowEvent, idempotencyKey }),
        }).catch(() => {
            // Delivery during teardown is best effort. Session expiry remains authoritative.
        });
    };
    const hide = (event: PageTransitionEvent) => {
        if (event.persisted || !canClose()) return;
        target.removeEventListener("pagehide", hide);
        notify("CLOSE");
    };
    target.addEventListener("pagehide", hide);
    notify("OPEN");
    return () => target.removeEventListener("pagehide", hide);
}
