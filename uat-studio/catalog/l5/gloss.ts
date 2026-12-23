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

// Characters that join a token into an email, URL, path or technical identifier.
// A term match touching any of these is part of the larger token, not prose, so it must
// stay as untouched text (for example `dev-admin@payment-gateway.local`, `/aml/cases`,
// `GATEWAY_CLEARING` or `TIMEOUT_HANG_ABOVE_STEP_TTL`).
function isIdentifierChar(ch: string): boolean {
  return (
    isAsciiWordChar(ch) ||
    ch === "_" ||
    ch === "-" ||
    ch === "@" ||
    ch === "/" ||
    ch === "\\"
  );
}

// A trailing/leading dot or colon only binds when it continues a token (domain, path segment,
// host:port, URL scheme or a dotted identifier). Sentence punctuation followed by space/end
// stays ordinary punctuation so terms at the end of a sentence still gloss.
function isJoiningPunctuation(text: string, pos: number, step: 1 | -1): boolean {
  const ch = text[pos] ?? "";
  if (ch !== "." && ch !== ":") return false;
  const neighbour = text[pos + step] ?? "";
  return isAsciiWordChar(neighbour) || neighbour === "_" || neighbour === "-";
}

function isTokenBoundaryBlocked(text: string, start: number, end: number): boolean {
  const before = start > 0 ? text[start - 1] ?? "" : "";
  if (before && (isIdentifierChar(before) || isJoiningPunctuation(text, start - 1, -1))) {
    return true;
  }
  const after = end < text.length ? text[end] ?? "" : "";
  if (after && (isIdentifierChar(after) || isJoiningPunctuation(text, end, 1))) {
    return true;
  }
  return false;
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
      if (isTokenBoundaryBlocked(text, index, index + len)) continue;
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
