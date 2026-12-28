import { afterEach, expect, test, vi } from "vitest";
import { trackCheckoutWindow } from "../../checkout-front/src/utils/security/checkoutWindow";

afterEach(() => vi.unstubAllGlobals());

test("each OTP tab closes once and ignores the back-forward cache and pending submissions", () => {
    const send = vi.fn().mockResolvedValue({});
    vi.stubGlobal("fetch", send);
    const tab = new EventTarget() as Window;
    const hide = (persisted: boolean) => tab.dispatchEvent(Object.assign(new Event("pagehide"), { persisted }));
    let submitting = true;
    const stop = trackCheckoutWindow("/cancel", () => !submitting, tab);
    hide(false);
    submitting = false;
    hide(true);
    expect(send).toHaveBeenCalledTimes(1);
    hide(false);
    hide(false);
    stop();
    const cleanup = trackCheckoutWindow("/cancel", () => true, tab);
    cleanup();
    hide(false);
    const events = send.mock.calls.map(([, options]) => JSON.parse(options.body));
    expect(events.map(event => event.windowEvent)).toEqual(["OPEN", "CLOSE", "OPEN"]);
    expect(events[0].idempotencyKey).toBe(events[1].idempotencyKey);
    expect(events[0].idempotencyKey).not.toBe(events[2].idempotencyKey);
    expect(send.mock.calls[1][1].keepalive).toBe(true);
});
