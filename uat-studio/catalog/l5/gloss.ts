import { TERMS } from "./terms.ts";
import type { GlossNode, Term } from "./types.ts";

function asciiLower(value: string): string {
  let out = "";
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code >= 65 && code <= 90) out += String.fromCharCode(code + 32);
    else out += value[i];
  }
  return out;
}

function isAsciiWordChar(ch: string): boolean {
  if (!ch) return false;
  const code = ch.charCodeAt(0);
  return (
    (code >= 48 && code <= 57) ||
    (code >= 65 && code <= 90) ||
    (code >= 97 && code <= 122)
  );
}

const SORTED_TERMS: Array<{ term: Term; lower: string }> = [...TERMS]
  .sort((a, b) => {
    if (b.term.length !== a.term.length) return b.term.length - a.term.length;
    const al = asciiLower(a.term);
    const bl = asciiLower(b.term);
    return al < bl ? -1 : al > bl ? 1 : 0;
  })
  .map((term) => ({ term, lower: asciiLower(term.term) }));

/**
 * Deterministic term-gloss rule (screens/00-shell-navigation.md):
 * longest-first, case-insensitive ASCII word-boundary matching, exact phrase terms
 * with regex metacharacters escaped (never interpreted), first match per screen gets
 * glossed=true, later matches are chips (glossed=false).
 */
export function GLOSS_TEXT(text: string, seen: Set<string>): GlossNode[] {
  if (!text) return [];
  const nodes: GlossNode[] = [];
  const lowerText = asciiLower(text);
  let buffer = "";
  let index = 0;

  while (index < text.length) {
    let matched: Term | null = null;
    for (const entry of SORTED_TERMS) {
      const len = entry.term.term.length;
      if (index + len > text.length) continue;
      if (lowerText.slice(index, index + len) !== entry.lower) continue;
      const before = index > 0 ? text[index - 1] ?? "" : "";
      const after = index + len < text.length ? text[index + len] ?? "" : "";
      if (before && isAsciiWordChar(before)) continue;
      if (after && isAsciiWordChar(after)) continue;
      matched = entry.term;
      break;
    }
    if (matched) {
      if (buffer) {
        nodes.push({ type: "text", text: buffer });
        buffer = "";
      }
      const alreadySeen = seen.has(matched.term);
      if (!alreadySeen) seen.add(matched.term);
      nodes.push({
        type: "term",
        text: text.slice(index, index + matched.term.length),
        term: matched,
        glossed: !alreadySeen,
      });
      index += matched.term.length;
    } else {
      buffer += text[index];
      index += 1;
    }
  }
  if (buffer) nodes.push({ type: "text", text: buffer });
  return nodes;
}
