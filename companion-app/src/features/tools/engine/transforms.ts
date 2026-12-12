/**
 * Transform pipeline simulator, ported from
 * `backend-rs/crates/pg-flow-engine/src/transform.rs` (`TRANSFORM_OPERATIONS`, 39 operations).
 *
 * The Rust engine keeps a JSON value between pipes and renders it with `stringify_value`
 * (strings unchanged, numbers without a trailing `.0`, arrays/objects as JSON). The sandbox
 * carries the intermediate value as text, but keeps the same argument order and the same
 * JS-compatible helpers: UTF-16 substring/mask lengths, `String(number)` rendering, UTF-16
 * key sorting and truncating `format_decimal`.
 *
 * `prepend`, `hmac_sha256`, `hmac_sha512` and `rsa_sha256_sign` take a secret reference in the
 * core. The sandbox has no secret resolver, so it accepts the literal value in argument 1 and
 * says so in the UI. Everything else matches the core argument list.
 */
import Decimal from "decimal.js";
import { toAsciiDigits } from "./arabic";
import { decimal, roundDecimal, safeDecimalString } from "./safeAmount";

export type TransformOperation = {
    op: string;
    args?: (string | number)[];
};

/** `TRANSFORM_OPERATIONS` in the same declaration order as the Rust engine. */
export const TRANSFORM_LIBRARY = [
    "scale",
    "MUL_INT",
    "DIV_DECIMAL",
    "round",
    "format_decimal",
    "to_int",
    "to_number",
    "to_string",
    "concat",
    "template",
    "lowercase",
    "uppercase",
    "trim",
    "pad_left",
    "pad_right",
    "substring",
    "mask",
    "prepend",
    "arabic_digits_to_ascii",
    "phone_normalize",
    "sort_keys",
    "values_only",
    "join_pairs",
    "format_date",
    "epoch_seconds",
    "epoch_millis",
    "uuid",
    "numeric_random",
    "base64_encode",
    "hex_lower",
    "hex_upper",
    "url_encode",
    "json_encode",
    "xml_escape",
    "sha256",
    "sha512",
    "hmac_sha256",
    "hmac_sha512",
    "rsa_sha256_sign",
] as const;

export type TransformName = (typeof TRANSFORM_LIBRARY)[number];

export interface TransformStep {
    operation: string;
    value: string;
}

export interface TransformResult {
    value: string;
    steps: TransformStep[];
    error?: string;
}

const textEncoder = new TextEncoder();

const bytesToHex = (bytes: Uint8Array): string =>
    Array.from(bytes)
        .map((byte) => byte.toString(16).padStart(2, "0"))
        .join("");

const bytesToBase64 = (bytes: Uint8Array): string => {
    let binary = "";
    for (const byte of bytes) binary += String.fromCharCode(byte);
    return globalThis.btoa(binary);
};

const base64ToBytes = (value: string): Uint8Array => {
    const binary = globalThis.atob(value.trim());
    const bytes = new Uint8Array(binary.length);
    for (let index = 0; index < binary.length; index += 1) bytes[index] = binary.charCodeAt(index);
    return bytes;
};

const hexToBytes = (value: string): Uint8Array => {
    const clean = value.replace(/^0x/i, "").replace(/\s+/g, "");
    if (clean.length % 2 !== 0 || /[^0-9a-f]/i.test(clean)) {
        throw new Error("HEX secret must contain an even number of hexadecimal characters.");
    }
    const bytes = new Uint8Array(clean.length / 2);
    for (let index = 0; index < clean.length; index += 2) bytes[index / 2] = Number.parseInt(clean.slice(index, index + 2), 16);
    return bytes;
};

const decodeSecret = (value: string, encoding: string): Uint8Array => {
    const normalized = (encoding || "UTF8").toUpperCase();
    if (normalized === "HEX") return hexToBytes(value);
    if (normalized === "BASE64") return base64ToBytes(value);
    return textEncoder.encode(value);
};

const pemToArrayBuffer = (pem: string): ArrayBuffer => {
    const body = pem
        .replace(/-----BEGIN [^-]+-----/g, "")
        .replace(/-----END [^-]+-----/g, "")
        .replace(/\s+/g, "");
    if (!body) throw new Error("RSA private key PEM is empty.");
    const bytes = base64ToBytes(body);
    const copy = new Uint8Array(bytes.byteLength);
    copy.set(bytes);
    return copy.buffer;
};

const integerArg = (args: (string | number)[] | undefined, index: number): number => {
    const value = args?.[index];
    const parsed = Number(value);
    if (!Number.isFinite(parsed) || !Number.isInteger(parsed) || parsed < 0) {
        throw new Error(`Argument ${index + 1} must be a non-negative integer.`);
    }
    return parsed;
};

const signedArg = (args: (string | number)[] | undefined, index: number): number => {
    const value = args?.[index];
    const parsed = Number(value);
    if (!Number.isFinite(parsed) || !Number.isInteger(parsed)) {
        throw new Error(`Argument ${index + 1} must be an integer.`);
    }
    return parsed;
};

export const normalizePhoneForTeaching = (
    input: string,
    style: "LOCAL_09" | "INTL_218" | "E164",
): string => {
    const original = String(input ?? "");
    let digits = toAsciiDigits(original)
        .split("")
        .filter((character) => /[0-9]/.test(character))
        .join("");
    if (digits.startsWith("00")) digits = digits.slice(2);
    if (style === "LOCAL_09") {
        if (digits.startsWith("218")) digits = digits.slice(3);
        if (digits.startsWith("0")) digits = digits.slice(1);
        if (digits.length !== 9) throw new Error("Phone number cannot be normalized to local 09 format.");
        return `0${digits}`;
    }
    if (digits.startsWith("0")) digits = `218${digits.slice(1)}`;
    if (!digits.startsWith("218")) digits = `218${digits}`;
    if (digits.length !== 12) throw new Error("Phone number cannot be normalized to Libyan format.");
    return style === "INTL_218" ? digits : `+${digits}`;
};

/** JS `.sort()` order: UTF-16 code units. */
const compareUtf16 = (left: string, right: string): number => {
    const limit = Math.min(left.length, right.length);
    for (let index = 0; index < limit; index += 1) {
        const diff = left.charCodeAt(index) - right.charCodeAt(index);
        if (diff !== 0) return diff;
    }
    return left.length - right.length;
};

const sortKeysUtf16 = (keys: string[]): string[] => [...keys].sort(compareUtf16);

const stringifyValue = (value: unknown): string => {
    if (value === null || value === undefined) return "";
    if (typeof value === "string") return value;
    if (typeof value === "number") return Number.isFinite(value) ? String(value) : "";
    if (typeof value === "boolean") return value ? "true" : "false";
    return JSON.stringify(value);
};

const parseJson = (value: string, expected: "object" | "any"): unknown => {
    let parsed: unknown;
    try {
        parsed = JSON.parse(value);
    } catch (error) {
        throw new Error(`Value is not JSON: ${(error as Error).message}`);
    }
    if (expected === "object" && (parsed === null || typeof parsed !== "object" || Array.isArray(parsed))) {
        throw new Error("Operation requires a JSON object.");
    }
    return parsed;
};

const sortObjectDeep = (value: unknown): unknown => {
    if (Array.isArray(value)) return value.map(sortObjectDeep);
    if (value !== null && typeof value === "object") {
        const sorted: Record<string, unknown> = {};
        for (const key of sortKeysUtf16(Object.keys(value as Record<string, unknown>))) {
            sorted[key] = sortObjectDeep((value as Record<string, unknown>)[key]);
        }
        return sorted;
    }
    return value;
};

const pad = (value: string, length: number, character: string, left: boolean): string => {
    if (value.length >= length) return value;
    const fill = character || " ";
    const padding = fill.repeat(length - value.length);
    return left ? `${padding}${value}` : `${value}${padding}`;
};

const utf16Units = (value: string): string[] => value.split("");

const parseDate = (value: string): Date | null => {
    const trimmed = value.trim();
    if (!trimmed) return null;
    if (/^-?\d+$/.test(trimmed)) {
        const millis = Number(trimmed);
        const date = new Date(millis);
        if (Number.isNaN(date.getTime())) throw new Error("Invalid date value.");
        return date;
    }
    if (/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) {
        const date = new Date(`${trimmed}T00:00:00.000Z`);
        if (Number.isNaN(date.getTime())) throw new Error("Invalid date value.");
        return date;
    }
    const date = new Date(trimmed.includes("T") ? trimmed : trimmed.replace(" ", "T") + "Z");
    if (Number.isNaN(date.getTime())) throw new Error("Invalid date value.");
    return date;
};

const formatDate = (date: Date, pattern: string, timezone: string): string => {
    let formatter: Intl.DateTimeFormat;
    try {
        formatter = new Intl.DateTimeFormat("en-GB", {
            timeZone: timezone,
            year: "numeric",
            month: "2-digit",
            day: "2-digit",
            hour: "2-digit",
            minute: "2-digit",
            second: "2-digit",
            hourCycle: "h23",
        });
    } catch {
        throw new Error("Timezone is invalid.");
    }
    const parts = Object.fromEntries(formatter.formatToParts(date).map((part) => [part.type, part.value]));
    const year = parts.year ?? "0000";
    const month = parts.month ?? "00";
    const day = parts.day ?? "00";
    const hour = parts.hour ?? "00";
    const minute = parts.minute ?? "00";
    const second = parts.second ?? "00";
    const milliseconds = String(date.getUTCMilliseconds()).padStart(3, "0");
    // The replacement order is observable (`MM` before `mm`), exactly as in the Rust engine.
    return pattern
        .replace(/YYYY/g, year)
        .replace(/MM/g, month)
        .replace(/DD/g, day)
        .replace(/HH/g, hour)
        .replace(/mm/g, minute)
        .replace(/ss/g, second)
        .replace(/SSS/g, milliseconds);
};

const renderTemplate = (pattern: string, value: string, args: (string | number)[]): string => {
    const named: Record<string, string> = { value };
    for (const argument of args.slice(1)) {
        const text = String(argument);
        const separator = text.indexOf("=");
        if (separator > 0) named[text.slice(0, separator)] = text.slice(separator + 1);
    }
    let output = "";
    let index = 0;
    while (index < pattern.length) {
        if (pattern[index] === "{") {
            const double = pattern[index + 1] === "{";
            const open = double ? 2 : 1;
            const close = double ? "}}" : "}";
            const start = index + open;
            const end = pattern.indexOf(close, start);
            if (end >= 0) {
                const key = pattern.slice(start, end);
                if (key && /^[A-Za-z0-9_.-]+$/.test(key)) {
                    output += named[key] ?? "";
                    index = end + close.length;
                    continue;
                }
            }
        }
        output += pattern[index];
        index += 1;
    }
    return output;
};

const applyOperation = async (value: string, operation: TransformOperation): Promise<string> => {
    const args = operation.args ?? [];
    switch (operation.op) {
        case "scale":
        case "MUL_INT":
            return safeDecimalString(decimal(value).mul(String(integerArg(args, 0))));
        case "DIV_DECIMAL": {
            const divisor = decimal(String(args[0] ?? "1"));
            if (divisor.isZero()) throw new Error("Decimal divisor cannot be zero.");
            const places = integerArg(args, 1);
            return safeDecimalString(decimal(value).div(divisor).toDecimalPlaces(places, Decimal.ROUND_HALF_UP));
        }
        case "round": {
            const mode = String(args[0] ?? "NONE").toUpperCase();
            const places = args.length > 1 ? integerArg(args, 1) : 0;
            if (!["NONE", "NEAREST", "UP", "DOWN"].includes(mode)) throw new Error("Rounding mode is invalid.");
            if (mode === "NONE") return safeDecimalString(value);
            return safeDecimalString(roundDecimal(value, places, mode as "NEAREST" | "UP" | "DOWN"));
        }
        case "format_decimal": {
            const places = integerArg(args, 0);
            return decimal(value).toDecimalPlaces(places, Decimal.ROUND_DOWN).toFixed(places);
        }
        case "to_int":
            return safeDecimalString(roundDecimal(value, 0, "DOWN"));
        case "to_number": {
            const parsed = Number(value.trim());
            return Number.isFinite(parsed) ? String(parsed) : "";
        }
        case "to_string":
            return value;
        case "concat":
            return `${value}${args.map((argument) => stringifyValue(argument)).join("")}`;
        case "template":
            return renderTemplate(String(args[0] ?? ""), value, args);
        case "lowercase":
            return value.toLowerCase();
        case "uppercase":
            return value.toUpperCase();
        case "trim":
            return value.replace(/^[\s\uFEFF]+|[\s\uFEFF]+$/g, "");
        case "pad_left":
            return pad(value, integerArg(args, 0), Array.from(String(args[1] ?? " "))[0] ?? " ", true);
        case "pad_right":
            return pad(value, integerArg(args, 0), Array.from(String(args[1] ?? " "))[0] ?? " ", false);
        case "substring": {
            const start = signedArg(args, 0);
            const end = args.length > 1 ? signedArg(args, 1) : undefined;
            return value.slice(start, end);
        }
        case "mask": {
            const visibleStart = integerArg(args, 0);
            const visibleEnd = integerArg(args, 1);
            const units = utf16Units(value);
            if (visibleStart + visibleEnd >= units.length) return "*".repeat(units.length);
            return units.slice(0, visibleStart).join("") + "*".repeat(units.length - visibleStart - visibleEnd) + units.slice(units.length - visibleEnd).join("");
        }
        case "prepend":
            return `${String(args[0] ?? "")}${value}`;
        case "arabic_digits_to_ascii":
            return toAsciiDigits(value);
        case "phone_normalize":
            return normalizePhoneForTeaching(value, String(args[0] ?? "E164").toUpperCase() as "LOCAL_09" | "INTL_218" | "E164");
        case "sort_keys": {
            const parsed = parseJson(value, "object");
            return JSON.stringify(sortObjectDeep(parsed));
        }
        case "values_only": {
            const parsed = parseJson(value, "object") as Record<string, unknown>;
            return JSON.stringify(Object.values(parsed));
        }
        case "join_pairs": {
            const parsed = parseJson(value, "object") as Record<string, unknown>;
            const separator = String(args[0] ?? "");
            const joiner = String(args[1] ?? "");
            return sortKeysUtf16(Object.keys(parsed))
                .map((key) => `${key}${separator}${stringifyValue(parsed[key])}`)
                .join(joiner);
        }
        case "format_date": {
            const date = parseDate(value) ?? new Date();
            return formatDate(date, String(args[0] ?? ""), String(args[1] ?? "UTC"));
        }
        case "epoch_seconds": {
            const date = parseDate(value) ?? new Date();
            return String(Math.floor(date.getTime() / 1000));
        }
        case "epoch_millis": {
            const date = parseDate(value) ?? new Date();
            return String(date.getTime());
        }
        case "uuid":
            return globalThis.crypto.randomUUID();
        case "numeric_random": {
            const length = integerArg(args, 0);
            const bytes = new Uint8Array(length);
            globalThis.crypto.getRandomValues(bytes);
            return Array.from(bytes)
                .map((byte) => String(byte % 10))
                .join("");
        }
        case "base64_encode":
            return bytesToBase64(textEncoder.encode(value));
        case "hex_lower":
            return bytesToHex(textEncoder.encode(value));
        case "hex_upper":
            return bytesToHex(textEncoder.encode(value)).toUpperCase();
        case "url_encode":
            return encodeURIComponent(value);
        case "json_encode":
            return JSON.stringify(value);
        case "xml_escape":
            return value
                .replace(/&/g, "&amp;")
                .replace(/</g, "&lt;")
                .replace(/>/g, "&gt;")
                .replace(/"/g, "&quot;")
                .replace(/'/g, "&apos;");
        case "sha256": {
            const digest = await globalThis.crypto.subtle.digest("SHA-256", textEncoder.encode(value) as unknown as BufferSource);
            return bytesToHex(new Uint8Array(digest));
        }
        case "sha512": {
            const digest = await globalThis.crypto.subtle.digest("SHA-512", textEncoder.encode(value) as unknown as BufferSource);
            return bytesToHex(new Uint8Array(digest));
        }
        case "hmac_sha256":
        case "hmac_sha512": {
            const secret = decodeSecret(String(args[0] ?? ""), String(args[1] ?? "UTF8"));
            const hash = operation.op === "hmac_sha256" ? "SHA-256" : "SHA-512";
            const key = await globalThis.crypto.subtle.importKey("raw", secret as unknown as BufferSource, { name: "HMAC", hash }, false, ["sign"]);
            const signature = await globalThis.crypto.subtle.sign("HMAC", key, textEncoder.encode(value) as unknown as BufferSource);
            return bytesToHex(new Uint8Array(signature));
        }
        case "rsa_sha256_sign": {
            const key = await globalThis.crypto.subtle.importKey(
                "pkcs8",
                pemToArrayBuffer(String(args[0] ?? "")),
                { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
                false,
                ["sign"],
            );
            const signature = await globalThis.crypto.subtle.sign("RSASSA-PKCS1-v1_5", key, textEncoder.encode(value) as unknown as BufferSource);
            return bytesToBase64(new Uint8Array(signature));
        }
        default:
            throw new Error(`Unknown operation "${operation.op}".`);
    }
};

export const operationLabel = (operation: TransformOperation): string =>
    `${operation.op}(${(operation.args ?? []).map((arg) => JSON.stringify(arg)).join(", ")})`;

export const applyTransforms = async (
    input: string,
    operations: TransformOperation[],
): Promise<TransformResult> => {
    const steps: TransformStep[] = [];
    let value = input;
    for (const operation of operations) {
        if (!TRANSFORM_LIBRARY.includes(operation.op as TransformName)) {
            return {
                value,
                steps,
                error: `Unknown operation "${operation.op}". Choose an operation from the closed library.`,
            };
        }
        try {
            value = await applyOperation(value, operation);
            steps.push({ operation: operationLabel(operation), value });
        } catch (error) {
            return {
                value,
                steps,
                error: (error as Error).message,
            };
        }
    }
    return { value, steps };
};

/** Argument hints shown by the sandbox (argument 1 first, as in the Rust pipe). */
export const TRANSFORM_ARG_HINTS: Record<TransformName, string> = {
    scale: '["1000"]',
    MUL_INT: '["1000"]',
    DIV_DECIMAL: '["100", 2]',
    round: '["NEAREST", 2]',
    format_decimal: "[2]",
    to_int: "[]",
    to_number: "[]",
    to_string: "[]",
    concat: '["-LYD"]',
    template: '["{value}-{currency}", "currency=LYD"]',
    lowercase: "[]",
    uppercase: "[]",
    trim: "[]",
    pad_left: '[10, "0"]',
    pad_right: '[10, "0"]',
    substring: "[0, 6]",
    mask: "[4, 4]",
    prepend: '["REF-"]',
    arabic_digits_to_ascii: "[]",
    phone_normalize: '["E164"]',
    sort_keys: "[]",
    values_only: "[]",
    join_pairs: '["=", "&"]',
    format_date: '["YYYY-MM-DD HH:mm:ss", "Africa/Tripoli"]',
    epoch_seconds: "[]",
    epoch_millis: "[]",
    uuid: "[]",
    numeric_random: "[6]",
    base64_encode: "[]",
    hex_lower: "[]",
    hex_upper: "[]",
    url_encode: "[]",
    json_encode: "[]",
    xml_escape: "[]",
    sha256: "[]",
    sha512: "[]",
    hmac_sha256: '["secret", "UTF8"]',
    hmac_sha512: '["secret", "UTF8"]',
    rsa_sha256_sign: '["-----BEGIN PRIVATE KEY-----..."]',
};
