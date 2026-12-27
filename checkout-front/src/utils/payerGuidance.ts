import { nextTick, onBeforeUnmount } from "vue";

// Only explicit transitions schedule movement. Never scroll from field updates.
export function usePayerGuidance() {
    let frame = 0;
    let revision = 0;
    const cancel = () => {
        revision++;
        cancelAnimationFrame(frame);
    };
    const events = ["wheel", "touchstart", "keydown", "pointerdown", "input"];
    for (const event of events) window.addEventListener(event, cancel, { passive: true });
    onBeforeUnmount(() => {
        cancel();
        for (const event of events) window.removeEventListener(event, cancel);
    });

    return async (selector: string, focus = false) => {
        cancel();
        const request = revision;
        await nextTick();
        if (request !== revision) return;
        frame = requestAnimationFrame(() => {
            const target = document.querySelector<HTMLElement>(selector);
            if (!target || request !== revision || document.querySelector('[aria-modal="true"]')) return;
            if (focus) target.focus({ preventScroll: true });
            const viewport = window.visualViewport;
            const top = (viewport?.offsetTop ?? 0) + 16;
            const bottom = top + (viewport?.height ?? window.innerHeight) - 32;
            const rect = target.getBoundingClientRect();
            const labelTop = rect.top - (target.matches("input") ? 36 : 0);
            const distance = rect.bottom > bottom ? rect.bottom - bottom : Math.min(0, labelTop - top);
            if (distance) window.scrollBy({ top: distance, behavior: "instant" });
        });
    };
}
