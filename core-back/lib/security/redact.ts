/**
 * S-SEC-07 redaction primitives (shared by the inbound guard, the error envelope and the request
 * logger).
 *
 * No imports: the error envelope imports this module, so it must not import `ApiError` back.
 */

export const REDACTED_PAN = "[REDACTED_PAN]";
export const REDACTED_FIELD = "[REDACTED]";

/** Field names that may never carry a card value. Normalised: lowercase, alphanumeric only. */
const PAN_FIELD_NAMES = new Set([
  "pan",
  "primaryaccountnumber",
  "cardnumber",
  "cardno",
  "cardnum",
  "card",
  "cvv",
  "cvc",
  "cvv2",
  "cvc2",
  "cardverificationvalue",
  "cardverificationcode",
  "cardsecuritycode",
  "securitycode",
  "securitynumber",
  "track1",
  "track2",
  "magstripe",
]);

const normaliseField = (name: string): string => name.toLowerCase().replace(/[^a-z0-9]/g, "");

/** True when the key names PAN/CVV data (`cardNumber`, `card_number`, `cvv`, …). */
export const panFieldName = (name: string): boolean => PAN_FIELD_NAMES.has(normaliseField(name));

/** Luhn check over an ASCII digit string (no separators). */
export const luhnValid = (digits: string): boolean => {
  if (!/^\d+$/.test(digits)) {
    return false;
  }
  let sum = 0;
  let double = false;
  for (let index = digits.length - 1; index >= 0; index -= 1) {
    let digit = digits.charCodeAt(index) - 48;
    if (double) {
      digit *= 2;
      if (digit > 9) {
        digit -= 9;
      }
    }
    sum += digit;
    double = !double;
  }
  return sum % 10 === 0;
};

/** True when the whole value is a 13–19 digit Luhn-valid PAN (separators allowed). */
export const isPanValue = (value: string): boolean => {
  const trimmed = value.trim();
  if (trimmed.length === 0) {
    return false;
  }
  const digits = trimmed.replace(/[ ._-]/g, "");
  return digits.length >= 13 && digits.length <= 19 && luhnValid(digits);
};

/** Byte ranges of PAN-shaped runs in arbitrary text. */
const panRanges = (text: string): Array<[number, number]> => {
  const ranges: Array<[number, number]> = [];
  let index = 0;
  while (index < text.length) {
    const start = index;
    let digits = "";
    let end = index;
    let lastDigitEnd = -1;
    while (end < text.length) {
      const character = text[end] as string;
      if (character >= "0" && character <= "9") {
        digits += character;
        lastDigitEnd = end + 1;
        end += 1;
      } else if (" ._-".includes(character) && digits.length > 0) {
        end += 1;
      } else {
        break;
      }
    }
    const candidateEnd = lastDigitEnd > start ? lastDigitEnd : start;
    if (
      digits.length >= 13
      && digits.length <= 19
      && luhnValid(digits)
    ) {
      ranges.push([start, candidateEnd]);
    }
    index = candidateEnd > start ? candidateEnd : Math.max(start + 1, end);
  }
  return ranges;
};

/** True when the text contains a PAN-shaped digit run. */
export const containsPanText = (text: string): boolean => panRanges(text).length > 0;

/** Replace PAN-shaped runs in free text. */
export const redactPanText = (text: string): string => {
  const ranges = panRanges(text);
  if (ranges.length === 0) {
    return text;
  }
  let output = "";
  let cursor = 0;
  for (const [start, end] of ranges) {
    output += text.slice(cursor, start) + REDACTED_PAN;
    cursor = end;
  }
  return output + text.slice(cursor);
};

/** Deep-redact a JSON-like value: PAN/CVV keys and PAN-shaped values. */
export const redactPanValue = (value: unknown, depth = 0): unknown => {
  if (depth > 32) {
    return REDACTED_FIELD;
  }
  if (typeof value === "string") {
    return isPanValue(value) ? REDACTED_PAN : redactPanText(value);
  }
  if (typeof value === "number" || typeof value === "bigint") {
    return isPanValue(String(value)) ? REDACTED_PAN : value;
  }
  if (Array.isArray(value)) {
    return value.map((entry) => redactPanValue(entry, depth + 1));
  }
  if (typeof value === "object" && value !== null) {
    const output: Record<string, unknown> = {};
    for (const [key, entry] of Object.entries(value as Record<string, unknown>)) {
      output[key] = panFieldName(key)
        ? REDACTED_FIELD
        : redactPanValue(entry, depth + 1);
    }
    return output;
  }
  return value;
};
