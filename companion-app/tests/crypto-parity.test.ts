import { describe, expect, test } from "vitest";
import {
    canonicalStringFor,
    compareUtf16,
    computeSignature,
    CRYPTO_ALGORITHMS,
    CRYPTO_MODES,
    filterFields,
    renderTemplate,
    type CryptoInput,
    type JsonValue,
} from "@/features/tools/engine/crypto";
import { fnv1a32Utf16 } from "@/features/tools/engine/evolution";

/**
 * Parity vectors.
 *
 * The canonical strings are the same cases as the Rust unit tests in
 * `backend-rs/crates/pg-crypto/src/canonical.rs` (`sorted_key_value_amp_sorts_like_js`,
 * `json_canonical_sorts_recursively`, `template_supports_double_and_single_braces`,
 * `excluded_fields_win`, `utf16_sort_differs_from_scalar_order`, `integral_numbers_render_like_javascript`).
 *
 * The digest values were calculated independently from the documented algorithm with Python:
 *   key   = b"local-demo-key" (UTF-8)
 *   msg   = b"C=&a=x&b=2"
 *   HMAC-SHA256 = hmac.new(key, msg, hashlib.sha256).hexdigest()
 *   HMAC-SHA512 = hmac.new(key, msg, hashlib.sha512).hexdigest()
 *   SHA-256     = hashlib.sha256(msg).hexdigest()
 * No value was copied from a browser run.
 */

const base = (overrides: Partial<CryptoInput>): CryptoInput => ({
    mode: "SORTED_KEY_VALUE_AMP",
    key: "local-demo-key",
    keyEncoding: "UTF8",
    outputEncoding: "HEX_LOWER",
    ...overrides,
});

const fields = (value: Record<string, JsonValue>): Record<string, JsonValue> => value;

describe("canonicalization parity", () => {
    test("sorted key=value& uses UTF-16 key order and JavaScript number text", () => {
        const result = canonicalStringFor(
            base({ fields: fields({ b: 2, a: "x", C: null }) }),
        );
        expect(result.error).toBeUndefined();
        expect(result.canonical).toBe("C=&a=x&b=2");
    });

    test("Moamalat and sorted key/value share the same canonical string", () => {
        const input = base({ fields: fields({ amount: "100.000", currency: "LYD" }) });
        const moamalat = canonicalStringFor({ ...input, mode: "MOAMALAT_SECURE_HASH" });
        const sorted = canonicalStringFor(input);
        expect(moamalat.canonical).toBe("amount=100.000&currency=LYD");
        expect(moamalat.canonical).toBe(sorted.canonical);
    });

    test("JSON canonical sorts every object recursively and keeps array order", () => {
        const result = canonicalStringFor(
            base({
                mode: "JSON_CANONICAL",
                fields: { b: { z: 1, a: 2 }, a: [{ y: 1, x: 2 }] },
            }),
        );
        expect(result.canonical).toBe('{"a":[{"x":2,"y":1}],"b":{"a":2,"z":1}}');
    });

    test("JSON canonical renders integral numbers like JavaScript and puts array indices first", () => {
        const result = canonicalStringFor(
            base({
                mode: "JSON_CANONICAL",
                fields: { amount: 10.0, rate: 1.5, list: [2.0], obj: { b: 1, 10: 2, "2": 3 } },
            }),
        );
        expect(result.canonical).toBe('{"amount":10,"list":[2],"obj":{"2":3,"10":2,"b":1},"rate":1.5}');
    });

    test("template supports double and single braces and dotted paths", () => {
        expect(
            renderTemplate("{{amount}}|{nested.id}|{missing}", {
                amount: "10.0000",
                nested: { id: 7 },
            }),
        ).toBe("10.0000|7|");
    });

    test("excluded fields win over included fields, case-insensitively", () => {
        const filtered = filterFields(
            { amount: "1", Hashed: "x", keep: "y" },
            ["AMOUNT", "HASHED", "KEEP"],
            ["hashed"],
        );
        expect(filtered).toEqual({ amount: "1", keep: "y" });
    });

    test("integral numbers render like JavaScript in key=value and JSON modes", () => {
        const input = base({ fields: { amount: 10.0, rate: 1.5, list: [2.0] } });
        expect(canonicalStringFor(input).canonical).toBe("amount=10&list=[2]&rate=1.5");
        expect(canonicalStringFor({ ...input, mode: "JSON_CANONICAL" }).canonical).toBe(
            '{"amount":10,"list":[2],"rate":1.5}',
        );
    });

    test("sorted values hash excludes hashed by default and honours a separator", () => {
        const result = canonicalStringFor(
            base({
                mode: "PLUTU_CALLBACK_HASH",
                fields: { amount: "1", hashed: "x" },
                valueSeparator: "|",
            }),
        );
        expect(result.canonical).toBe("1");
    });

    test("UTF-16 ordering differs from locale order", () => {
        // U+1F600 is the surrogate pair D83D DE00; U+FFFD is FF FD. D83D < FF FD.
        expect(compareUtf16("\u{1F600}", "\u{FFFD}")).toBeLessThan(0);
        expect(
            canonicalStringFor(base({ fields: { ["\uFFFD"]: "replacement", ["\u{1F600}"]: "grin" } })).canonical,
        ).toBe("\u{1F600}=grin&\uFFFD=replacement");
    });

    test("Dpay and sorted-values aliases use the same branches", () => {
        expect(
            canonicalStringFor(
                base({
                    mode: "DPAY_WEBHOOK_VERIFY",
                    timestamp: "1700000000",
                    rawBody: "{}",
                }),
            ).canonical,
        ).toBe("1700000000.{}");
        expect(
            canonicalStringFor(base({ mode: "SORTED_VALUES_HASH", fields: { b: "2", a: "1" }, valueSeparator: "|" }))
                .canonical,
        ).toBe("1|2");
    });

    test("the UI lists exactly ten modes and four algorithms", () => {
        expect(CRYPTO_MODES).toHaveLength(10);
        expect(new Set(CRYPTO_MODES).size).toBe(10);
        expect(CRYPTO_ALGORITHMS).toEqual(["HMAC_SHA256", "HMAC_SHA512", "RSA_SHA256", "SHA256"]);
    });

    test("timestamp-dot-raw-body and raw-body modes", () => {
        expect(
            canonicalStringFor(
                base({
                    mode: "TIMESTAMP_DOT_RAW_BODY",
                    timestamp: "1700000000",
                    rawBody: '{"amount":"100.000"}',
                }),
            ).canonical,
        ).toBe('1700000000.{"amount":"100.000"}');
        expect(canonicalStringFor(base({ mode: "RAW_BODY", rawBody: "a=1&b=2" })).canonical).toBe("a=1&b=2");
        expect(canonicalStringFor(base({ mode: "MYPAY_RAW_BODY", rawBody: "{}" })).canonical).toBe("{}");
    });

    test("missing inputs produce the same errors as the core", () => {
        expect(canonicalStringFor(base({ mode: "TIMESTAMP_DOT_RAW_BODY" })).error).toMatch(/Timestamp and raw body/);
        expect(canonicalStringFor(base({ mode: "TEMPLATE_STRING" })).error).toMatch(/template string/);
        expect(canonicalStringFor(base({ mode: "RAW_BODY" })).error).toMatch(/Raw body/);
    });
});

describe("digest parity", () => {
    test("HMAC-SHA256 matches the independently calculated vector", async () => {
        const result = await computeSignature(
            base({ algorithm: "HMAC_SHA256", fields: fields({ b: 2, a: "x", C: null }) }),
        );
        expect(result.canonical).toBe("C=&a=x&b=2");
        expect(result.output).toBe("0f21e0e27f469763f6e5a91a8feea22823ae9f70d698d0c0a5101496a6222adf");
    });

    test("HMAC-SHA512 and output encodings match the independently calculated vectors", async () => {
        const message = '{"amount":"100.000","currency":"LYD"}';
        const hmac512 = await computeSignature(
            base({
                algorithm: "HMAC_SHA512",
                mode: "RAW_BODY",
                rawBody: message,
                outputEncoding: "HEX_UPPER",
            }),
        );
        expect(hmac512.output).toBe(
            "F616CE27CF85A3BB4C45A81377F48D259AC5CF34E08EC4C3171AE5ADCE75E87C8402D145FDBD874AC2DCAAAE08B92186DFD0990D1A0F25759A7C8CF3154BF347",
        );
        const base64 = await computeSignature(
            base({
                algorithm: "HMAC_SHA256",
                mode: "TIMESTAMP_DOT_RAW_BODY",
                timestamp: "1700000000",
                rawBody: '{"amount":"100.000"}',
                outputEncoding: "BASE64",
            }),
        );
        expect(base64.output).toBe("6xp4Kvq1J6nKkfheAIKsiXwdTw9YkbvGsxhquiT5gBI=");
    });

    test("numeric key encoding is decoded before HMAC", async () => {
        const hexKey = await computeSignature(
            base({ algorithm: "HMAC_SHA256", mode: "RAW_BODY", rawBody: "abc", key: "6b6579", keyEncoding: "HEX" }),
        );
        expect(hexKey.output).toBe("9c196e32dc0175f86f4b1cb89289d6619de6bee699e4c378e68309ed97a1a6ab");
    });

    test("SHA-256 digest matches the independent vector", async () => {
        const sha256 = await computeSignature(base({ algorithm: "SHA256", mode: "RAW_BODY", rawBody: "abc" }));
        expect(sha256.output).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        expect(sha256.keyBytes).toBe(0);
    });

    test("RSA-SHA256 signs the canonical string and the public key verifies it", async () => {
        const pair = (await globalThis.crypto.subtle.generateKey(
            {
                name: "RSASSA-PKCS1-v1_5",
                modulusLength: 2048,
                publicExponent: new Uint8Array([1, 0, 1]),
                hash: "SHA-256",
            },
            true,
            ["sign", "verify"],
        )) as CryptoKeyPair;
        const pkcs8 = new Uint8Array(await globalThis.crypto.subtle.exportKey("pkcs8", pair.privateKey));
        let binary = "";
        for (const byte of pkcs8) binary += String.fromCharCode(byte);
        const pem = `-----BEGIN PRIVATE KEY-----\n${globalThis.btoa(binary)}\n-----END PRIVATE KEY-----`;
        const input = base({
            algorithm: "RSA_SHA256",
            mode: "RAW_BODY",
            rawBody: "amount=10.0000&currency=LYD",
            privateKeyPem: pem,
            outputEncoding: "BASE64",
        });
        const result = await computeSignature(input);
        expect(result.error).toBeUndefined();
        const signature = Uint8Array.from(globalThis.atob(result.output), (character) => character.charCodeAt(0));
        const verified = await globalThis.crypto.subtle.verify(
            "RSASSA-PKCS1-v1_5",
            pair.publicKey,
            signature as unknown as BufferSource,
            new TextEncoder().encode(result.canonical) as unknown as BufferSource,
        );
        expect(verified).toBe(true);
        const hexRequested = await computeSignature({ ...input, outputEncoding: "HEX_LOWER" });
        const hexSignature = Uint8Array.from(
            hexRequested.output.match(/.{2}/g)?.map((pair) => Number.parseInt(pair, 16)) ?? [],
        );
        const hexVerified = await globalThis.crypto.subtle.verify(
            "RSASSA-PKCS1-v1_5",
            pair.publicKey,
            hexSignature as unknown as BufferSource,
            new TextEncoder().encode(hexRequested.canonical) as unknown as BufferSource,
        );
        expect(hexVerified).toBe(true);
    });
});

describe("feature flag bucket parity", () => {
    test("FNV-1a 32 over UTF-16 matches the Rust hash", () => {
        expect(fnv1a32Utf16("M-100")).toBe(3547247690);
        expect(fnv1a32Utf16("M-200")).toBe(1423396383);
        expect(fnv1a32Utf16("merchant-1")).toBe(344800283);
        expect(fnv1a32Utf16("\u{1F600}")).toBe(3409036472);
    });
});
