// Minimal typed DOM helper for the v3.2 UAT Studio SPA (no framework/runtime dependencies).
export type Child = Node | string | number | null | undefined | false | Child[];

export interface Attrs {
  [key: string]: unknown;
}

export function h(tag: string, attrs: Attrs | null = null, ...children: Child[]): HTMLElement {
  const node = document.createElement(tag);
  if (attrs) {
    for (const [key, raw] of Object.entries(attrs)) {
      if (raw === null || raw === undefined || raw === false) continue;
      if (key === "class" || key === "className") node.className = String(raw);
      else if (key === "dataset" && typeof raw === "object" && raw !== null) {
        for (const [dk, dv] of Object.entries(raw as Record<string, unknown>)) {
          if (dv !== null && dv !== undefined && dv !== false) {
            (node.dataset as Record<string, string>)[dk] = String(dv);
          }
        }
      } else if (key === "htmlFor") node.setAttribute("for", String(raw));
      else if (key === "value" && (node instanceof HTMLInputElement || node instanceof HTMLTextAreaElement)) {
        node.value = String(raw);
      } else if (key === "checked" && node instanceof HTMLInputElement) {
        node.checked = Boolean(raw);
      } else if (key.startsWith("on") && typeof raw === "function") {
        node.addEventListener(key.slice(2).toLowerCase(), raw as EventListener);
      } else if (raw === true) node.setAttribute(key, "");
      else node.setAttribute(key, String(raw));
    }
  }
  appendChildren(node, children);
  return node;
}

export function appendChildren(parent: Node, children: Child[]): void {
  for (const child of children) {
    if (child === null || child === undefined || child === false) continue;
    if (Array.isArray(child)) appendChildren(parent, child);
    else if (child instanceof Node) parent.appendChild(child);
    else parent.appendChild(document.createTextNode(String(child)));
  }
}

export function clear(node: Node): void {
  while (node.firstChild) node.removeChild(node.firstChild);
}

export function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return "—";
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return iso;
  return parsed.toISOString().replace("T", " ").replace(/\.\d+Z$/, "Z");
}

export function money(value: unknown): string {
  if (value === null || value === undefined || value === "") return "—";
  return String(value);
}
