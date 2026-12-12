/**
 * Declarative signing canonicalisation, ported from
 * `backend-rs/crates/pg-crypto/src/canonical.rs` (which is itself the reference for the Rust core).
 *
 * The semantics that matter for parity:
 * - key ordering is JavaScript `.sort()` order: UTF-16 code units, not locale collation;
 * - a number is rendered with `String(number)` (`10.0` becomes `10`);
 * - `null` renders as an empty string;
 * - include/exclude matching is case-insensitive and exclusion wins;
 * - `JSON_CANONICAL` sorts every object recursively, while a nested object inside a
 *   `key=value` canonical string keeps its insertion order (with array indices first, as
 *   JavaScript always enumerates them).
 */

export type CryptoMode =
    | "MOAMALAT_SECURE_HASH"
    | "DPAY_WEBHOOK_VERIFY"
    | "PLUTU_CALLBACK_HASH"
    | "MYPAY_RAW_BODY"
    | "SORTED_KEY_VALUE_AMP"
    | "TIMESTAMP_DOT_RAW_BODY"
    | "SORTED_VALUES_HASH"
    | "TEMPLATE_STRING"
    | "JSON_CANONICAL"
    | "RAW_BODY";

export type CryptoAlgorithm = "HMAC_SHA256" | "HMAC_SHA512" | "RSA_SHA256" | "SHA256";
export type KeyEncoding = "UTF8" | "HEX" | "BASE64";
export type OutputEncoding = "HEX_LOWER" | "HEX_UPPER" | "BASE64";

export type JsonValue = null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };

export interface CryptoInput {
    mode: CryptoMode;
    algorithm?: CryptoAlgorithm;
    key: string;
    keyEncoding: KeyEncoding;
    outputEncoding: OutputEncoding;
    fields?: Record<string, JsonValue>;
    rawBody?: string;
    timestamp?: string;
    includedFields?: string[];
    excludedFields?: string[];
    templateString?: string;
    valueSeparator?: string;
    privateKeyPem?: string;
}

export interface CryptoCanonicalResult {
    canonical: string;
    error?: string;
}

export interface CryptoResult {
    canonical: string;
    canonicalVisible: string;
    keyBytes: number;
    canonicalBytes: number;
    output: string;
    error?: string;
}

const textEncoder = new TextEncoder();

export const CRYPTO_MODES: CryptoMode[] = [
    "MOAMALAT_SECURE_HASH",
    "DPAY_WEBHOOK_VERIFY",
    "PLUTU_CALLBACK_HASH",
    "MYPAY_RAW_BODY",
    "SORTED_KEY_VALUE_AMP",
    "TIMESTAMP_DOT_RAW_BODY",
    "SORTED_VALUES_HASH",
    "TEMPLATE_STRING",
    "JSON_CANONICAL",
    "RAW_BODY",
];

export const CRYPTO_ALGORITHMS: CryptoAlgorithm[] = [
    "HMAC_SHA256",
    "HMAC_SHA512",
    "RSA_SHA256",
    "SHA256",
];

export const CRYPTO_MODE_LABELS: Record<CryptoMode, string> = {
    MOAMALAT_SECURE_HASH: "Moamalat secure hash (sorted key=value&)",
    DPAY_WEBHOOK_VERIFY: "Dpay webhook (timestamp.raw body)",
    PLUTU_CALLBACK_HASH: "Plutu callback (sorted values)",
    MYPAY_RAW_BODY: "Mypay (raw body)",
    SORTED_KEY_VALUE_AMP: "Sorted key=value with &",
    TIMESTAMP_DOT_RAW_BODY: "timestamp.raw-body",
    SORTED_VALUES_HASH: "Sorted values concatenated",
    TEMPLATE_STRING: "Template string",
    JSON_CANONICAL: "JSON canonical (recursively sorted)",
    RAW_BODY: "Raw body",
};

export const CRYPTO_ALGORITHM_LABELS: Record<CryptoAlgorithm, string> = {
    HMAC_SHA256: "HMAC-SHA256",
    HMAC_SHA512: "HMAC-SHA512",
    RSA_SHA256: "RSA-SHA256 (PKCS#1 v1.5)",
    SHA256: "SHA-256 (digest of the canonical string)",
};

const bytesToHex = (bytes: Uint8Array): string =>
    Array.from(bytes)
        .map((byte) => byte.toString(16).padStart(2, "0"))
        .join("");

const bytesToBase64 = (bytes: Uint8Array): string => {
    let binary = "";
    for (const byte of bytes) binary += String.fromCharCode(byte);
    return globalThis.btoa(binary);
};

const hexToBytes = (value: string): Uint8Array => {
    const clean = value.replace(/^0x/i, "").replace(/\s+/g, "");
    if (clean.length % 2 !== 0 || /[^0-9a-f]/i.test(clean)) {
        throw new Error("HEX key must contain an even number of hexadecimal characters.");
    }
    const bytes = new Uint8Array(clean.length / 2);
    for (let index = 0; index < clean.length; index += 2) {
        bytes[index / 2] = Number.parseInt(clean.slice(index, index + 2), 16);
    }
    return bytes;
};

const base64ToBytes = (value: string): Uint8Array => {
    const binary = globalThis.atob(value.trim());
    const bytes = new Uint8Array(binary.length);
    for (let index = 0; index < binary.length; index += 1) {
        bytes[index] = binary.charCodeAt(index);
    }
    return bytes;
};

export const decodeKey = (key: string, encoding: KeyEncoding): Uint8Array => {
    if (encoding === "HEX") return hexToBytes(key);
    if (encoding === "BASE64") return base64ToBytes(key);
    return textEncoder.encode(key);
};

/** JavaScript `.sort()` compares UTF-16 code units, not Unicode scalar values or locale order. */
export const compareUtf16 = (left: string, right: string): number => {
    const a = left.length;
    const b = right.length;
    const limit = Math.min(a, b);
    for (let index = 0; index < limit; index += 1) {
        const diff = left.charCodeAt(index) - right.charCodeAt(index);
        if (diff !== 0) return diff;
    }
    return a - b;
};

export const sortKeysUtf16 = (keys: string[]): string[] => [...keys].sort(compareUtf16);

const normalizeList = (value: string[] | undefined): string[] => value ?? [];

/** Case-insensitive include/exclude filter; exclusion wins. */
export const filterFields = (
    fields: Record<string, JsonValue>,
    includedFields?: string[],
    excludedFields?: string[],
): Record<string, JsonValue> => {
    const excluded = new Set((excludedFields ?? []).map((field) => field.toLowerCase()));
    const includedList = includedFields ?? [];
    const included = includedList.length > 0 ? new Set(includedList.map((field) => field.toLowerCase())) : null;
    const output: Record<string, JsonValue> = {};
    for (const [key, value] of Object.entries(fields)) {
        const normalized = key.toLowerCase();
        if (excluded.has(normalized)) continue;
        if (included && !included.has(normalized)) continue;
        output[key] = value;
    }
    return output;
};

/** `String(number)` exactly as JavaScript renders a JSON number. */
export const jsNumberText = (value: number): string => {
    if (!Number.isFinite(value)) return "null";
    return String(value);
};

const nestedCanonicalJson = (value: JsonValue): string => JSON.stringify(value);

/** The canonical scalar for a `key=value` or sorted-values string. */
export const canonicalValue = (value: JsonValue): string => {
    if (value === null) return "";
    if (typeof value === "string") return value;
    if (typeof value === "boolean") return value ? "true" : "false";
    if (typeof value === "number") return jsNumberText(value);
    return nestedCanonicalJson(value);
};

/** Recursively sorted JSON used by `JSON_CANONICAL` (JS enumeration puts array indices first). */
export const canonicalJson = (value: JsonValue): string => {
    const sortDeep = (entry: JsonValue): JsonValue => {
        if (Array.isArray(entry)) return entry.map(sortDeep);
        if (entry !== null && typeof entry === "object") {
            const sorted: Record<string, JsonValue> = {};
            for (const key of sortKeysUtf16(Object.keys(entry))) {
                sorted[key] = sortDeep((entry as Record<string, JsonValue>)[key] ?? null);
            }
            return sorted;
        }
        return entry;
    };
    return JSON.stringify(sortDeep(value));
};

const sortedKeyValueAmp = (fields: Record<string, JsonValue>): string =>
    sortKeysUtf16(Object.keys(fields))
        .map((key) => `${key}=${canonicalValue(fields[key] ?? null)}`)
        .join("&");

const sortedValuesHash = (
    fields: Record<string, JsonValue>,
    excludedFields: string[] | undefined,
    valueSeparator: string,
): string => {
    const excluded = new Set(normalizeList(excludedFields).map((field) => field.toLowerCase()));
    return sortKeysUtf16(Object.keys(fields))
        .filter((key) => !excluded.has(key.toLowerCase()))
        .map((key) => canonicalValue(fields[key] ?? null))
        .join(valueSeparator);
};

const readFieldPath = (fields: Record<string, JsonValue>, path: string): JsonValue | undefined => {
    if (Object.prototype.hasOwnProperty.call(fields, path)) return fields[path];
    const segments = path.split(".");
    const first = segments[0];
    let current: JsonValue | undefined = first === undefined ? undefined : fields[first];
    for (const segment of segments.slice(1)) {
        if (current === null || typeof current !== "object" || Array.isArray(current)) return undefined;
        current = (current as Record<string, JsonValue>)[segment];
    }
    return current;
};

/** `{key}` and `{{key}}`; dotted paths are supported; an unknown key renders empty. */
export const renderTemplate = (template: string, fields: Record<string, JsonValue>): string => {
    let output = "";
    let index = 0;
    while (index < template.length) {
        if (template[index] === "{") {
            const double = template[index + 1] === "{";
            const openLength = double ? 2 : 1;
            const close = double ? "}}" : "}";
            const start = index + openLength;
            const end = template.indexOf(close, start);
            if (end >= 0) {
                const key = template.slice(start, end);
                if (key && /^[A-Za-z0-9_.-]+$/.test(key)) {
                    const value = readFieldPath(fields, key);
                    if (value !== undefined) output += canonicalValue(value);
                    index = end + close.length;
                    continue;
                }
            }
        }
        output += template[index];
        index += 1;
    }
    return output;
};

export const canonicalStringFor = (input: CryptoInput): CryptoCanonicalResult => {
    const fields = input.fields ?? {};
    switch (input.mode) {
        case "MOAMALAT_SECURE_HASH":
        case "SORTED_KEY_VALUE_AMP":
            return { canonical: sortedKeyValueAmp(filterFields(fields, input.includedFields, input.excludedFields)) };
        case "DPAY_WEBHOOK_VERIFY":
        case "TIMESTAMP_DOT_RAW_BODY":
            if (input.timestamp === undefined || input.rawBody === undefined) {
                return {
                    canonical: "",
                    error: "Timestamp and raw body are required for timestamp-dot-raw-body canonicalization",
                };
            }
            return { canonical: `${input.timestamp}.${input.rawBody}` };
        case "PLUTU_CALLBACK_HASH":
        case "SORTED_VALUES_HASH": {
            const excluded =
                input.excludedFields && input.excludedFields.length > 0 ? input.excludedFields : ["hashed"];
            return {
                canonical: sortedValuesHash(
                    filterFields(fields, input.includedFields, undefined),
                    excluded,
                    input.valueSeparator ?? "",
                ),
            };
        }
        case "TEMPLATE_STRING":
            if (input.templateString === undefined) {
                return { canonical: "", error: "A template string is required for template-string canonicalization" };
            }
            return { canonical: renderTemplate(input.templateString, filterFields(fields, input.includedFields, input.excludedFields)) };
        case "JSON_CANONICAL":
            return { canonical: canonicalJson(filterFields(fields, input.includedFields, input.excludedFields)) };
        case "MYPAY_RAW_BODY":
        case "RAW_BODY":
            if (input.rawBody === undefined) {
                return { canonical: "", error: "Raw body is required for raw-body canonicalization" };
            }
            return { canonical: input.rawBody };
        default:
            return { canonical: "", error: `Unknown canonicalization mode "${String(input.mode)}"` };
    }
};

export const visibleCanonicalString = (canonical: string): string =>
    canonical.replace(/\n/g, "\\n").replace(/\r/g, "\\r").replace(/\t/g, "\\t");

const encodeOutput = (bytes: Uint8Array, encoding: OutputEncoding): string => {
    if (encoding === "BASE64") return bytesToBase64(bytes);
    const hex = bytesToHex(bytes);
    return encoding === "HEX_UPPER" ? hex.toUpperCase() : hex;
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

export const computeSignature = async (input: CryptoInput): Promise<CryptoResult> => {
    const algorithm = input.algorithm ?? "HMAC_SHA256";
    try {
        const keyBytes = algorithm === "SHA256" ? new Uint8Array() : decodeKey(input.key, input.keyEncoding);
        const canonical = canonicalStringFor(input);
        if (canonical.error) {
            return {
                canonical: "",
                canonicalVisible: "",
                keyBytes: 0,
                canonicalBytes: 0,
                output: "",
                error: canonical.error,
            };
        }
        const data = textEncoder.encode(canonical.canonical);
        let output: string;
        if (algorithm === "SHA256") {
            const digest = await globalThis.crypto.subtle.digest("SHA-256", data as unknown as BufferSource);
            output = encodeOutput(new Uint8Array(digest), input.outputEncoding);
        } else if (algorithm === "HMAC_SHA256" || algorithm === "HMAC_SHA512") {
            const hash = algorithm === "HMAC_SHA256" ? "SHA-256" : "SHA-512";
            const key = await globalThis.crypto.subtle.importKey(
                "raw",
                keyBytes as unknown as BufferSource,
                { name: "HMAC", hash },
                false,
                ["sign"],
            );
            const signature = await globalThis.crypto.subtle.sign("HMAC", key, data as unknown as BufferSource);
            output = encodeOutput(new Uint8Array(signature), input.outputEncoding);
        } else if (algorithm === "RSA_SHA256") {
            if (!input.privateKeyPem?.trim()) throw new Error("RSA-SHA256 needs a PKCS#8 private key PEM.");
            const key = await globalThis.crypto.subtle.importKey(
                "pkcs8",
                pemToArrayBuffer(input.privateKeyPem),
                { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
                false,
                ["sign"],
            );
            const signature = await globalThis.crypto.subtle.sign(
                "RSASSA-PKCS1-v1_5",
                key,
                data as unknown as BufferSource,
            );
            output = encodeOutput(new Uint8Array(signature), input.outputEncoding);
        } else {
            throw new Error(`Unknown algorithm "${String(algorithm)}"`);
        }
        return {
            canonical: canonical.canonical,
            canonicalVisible: visibleCanonicalString(canonical.canonical),
            keyBytes: algorithm === "SHA256" ? 0 : keyBytes.length,
            canonicalBytes: data.length,
            output,
        };
    } catch (error) {
        return {
            canonical: "",
            canonicalVisible: "",
            keyBytes: 0,
            canonicalBytes: 0,
            output: "",
            error: (error as Error).message,
        };
    }
};

export const signaturesMatch = (left: string, right: string): boolean =>
    left.trim().toLowerCase() === right.trim().toLowerCase();

export const COMMON_SIGNATURE_FAILURES = [
    "Wrong key encoding: the partner gave the key in HEX or BASE64, not plain text.",
    "Wrong field order or field set: a field was added, removed, or sorted differently.",
    "Wrong output case: the partner expects HEX_UPPER or HEX_LOWER, or BASE64.",
    "Wrong canonical mode: a partner that signs a template string is not signing sorted key=value.",
    "A number rendered differently: JavaScript prints 10.0 as 10 and the signature covers that text.",
    "A missing include or exclude rule: exclusion wins, and the match is case-insensitive.",
    "RSA: the private key is not PKCS#8, or the partner expects a different output encoding.",
];
