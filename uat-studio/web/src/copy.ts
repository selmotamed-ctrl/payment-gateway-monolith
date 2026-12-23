import { h } from "./dom.ts";
import { t } from "./i18n.ts";

// Copy buttons copy only the explicit visible non-secret value passed by the caller.
// Never pass passwords, tokens, OTP codes or test tokens here.
export function copyText(text: string): void {
  const nav = typeof navigator !== "undefined" ? (navigator as Navigator & { clipboard?: Clipboard }) : null;
  if (nav?.clipboard && typeof nav.clipboard.writeText === "function") {
    void nav.clipboard.writeText(text).catch(() => fallbackCopy(text));
    return;
  }
  fallbackCopy(text);
}

function fallbackCopy(text: string): void {
  if (typeof document === "undefined") return;
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  try {
    document.execCommand("copy");
  } catch {
    // clipboard unavailable
  }
  area.remove();
}

export const COPY_FEEDBACK_MS = 1500;

export function createCopyButton(text: string, accessibleLabel?: string): HTMLButtonElement {
  const label = accessibleLabel
    ? `${accessibleLabel} ${t("copy")}`
    : t("copy");
  const btn = h(
    "button",
    {
      type: "button",
      class: "btn copy-btn",
      "aria-label": label,
    },
    t("copy"),
  ) as HTMLButtonElement;
  btn.addEventListener("click", (event: Event) => {
    event.preventDefault();
    event.stopPropagation();
    copyText(text);
    btn.textContent = t("copied");
    btn.setAttribute("aria-label", accessibleLabel ? `${accessibleLabel} ${t("copied")}` : t("copied"));
    window.setTimeout(() => {
      if (!document.contains(btn)) return;
      btn.textContent = t("copy");
      btn.setAttribute("aria-label", accessibleLabel ? `${accessibleLabel} ${t("copy")}` : t("copy"));
    }, COPY_FEEDBACK_MS);
  });
  return btn;
}

// Render glossed text and append a Copy button after the first occurrence of each
// allowlisted long example ID/value. Only visible, explicitly listed non-secret tokens
// are copied; the surrounding authored text is unchanged.
export function appendCopyableText(
  parent: Node,
  gloss: (text: string) => DocumentFragment,
  text: string,
  tokens: readonly string[],
  used?: Set<string>,
): void {
  if (!text) return;
  let remaining = text;
  const active = tokens.filter((tok) => tok.length > 0 && !(used && used.has(tok)));
  if (active.length === 0) {
    parent.appendChild(gloss(remaining));
    return;
  }
  while (remaining.length > 0) {
    let best: { idx: number; tok: string } | null = null;
    for (const tok of active) {
      if (used && used.has(tok)) continue;
      const idx = remaining.indexOf(tok);
      if (idx < 0) continue;
      if (!best || idx < best.idx || (idx === best.idx && tok.length > best.tok.length)) {
        best = { idx, tok };
      }
    }
    if (!best) {
      parent.appendChild(gloss(remaining));
      remaining = "";
      break;
    }
    const before = remaining.slice(0, best.idx);
    if (before) parent.appendChild(gloss(before));
    const valueSpan = h("span", { class: "copyable-value" });
    valueSpan.appendChild(h("span", { class: "copyable-token" }, best.tok));
    valueSpan.appendChild(document.createTextNode(" "));
    valueSpan.appendChild(createCopyButton(best.tok));
    parent.appendChild(valueSpan);
    if (used) used.add(best.tok);
    remaining = remaining.slice(best.idx + best.tok.length);
  }
}
