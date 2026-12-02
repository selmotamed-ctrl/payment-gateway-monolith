import { describe, expect, test } from "vitest";
import { applyTransforms, TRANSFORM_LIBRARY } from "@/features/tools/engine/transforms";

/**
 * Transform parity tests.
 *
 * Expected digests are calculated independently with Python:
 *   sha256(b"abc") = ba7816bf…
 *   sha512(b"abc") = ddaf35a1…
 *   hmac_sha256(b"key", b"abc") = 9c196e32…
 * The other expected values follow `backend-rs/crates/pg-flow-engine/src/transform.rs`:
 * `decimal_to_plain_string` trims trailing zeros, `format_decimal` truncates to the requested
 * places, `mask` returns all stars when the visible ends cover the string, and
 * `phone_normalize` defaults to E.164.
 */

const run = async (input: string, op: string, args: (string | number)[] = []): Promise<string> => {
    const result = await applyTransforms(input, [{ op, args }]);
    if (result.error) throw new Error(result.error);
    return result.value;
};

describe("transform library", () => {
    test("contains the complete 39-operation core library", () => {
        expect(TRANSFORM_LIBRARY).toHaveLength(39);
        expect(new Set(TRANSFORM_LIBRARY).size).toBe(39);
        expect(TRANSFORM_LIBRARY).toContain("MUL_INT");
        expect(TRANSFORM_LIBRARY).toContain("DIV_DECIMAL");
        expect(TRANSFORM_LIBRARY).toContain("rsa_sha256_sign");
    });

    test("every declared operation is handled by the dispatcher", async () => {
        for (const op of TRANSFORM_LIBRARY) {
            const result = await applyTransforms("{}", [{ op, args: [] }]);
            expect(result.error ?? "", op).not.toMatch(/Unknown operation/);
        }
    });

    test("decimal operations follow the core rendering", async () => {
        expect(await run("100.000", "scale", [1000])).toBe("100000");
        expect(await run("100.000", "MUL_INT", [3])).toBe("300");
        expect(await run("10.000", "DIV_DECIMAL", ["3", 2])).toBe("3.33");
        expect(await run("1.005", "format_decimal", [2])).toBe("1.00");
        expect(await run("1.005", "round", ["NEAREST", 2])).toBe("1.01");
        expect(await run("2.9", "to_int")).toBe("2");
        expect(await run("-2.9", "to_int")).toBe("-2");
        expect(await run("1.50", "to_number")).toBe("1.5");
    });

    test("string helpers use UTF-16 lengths and JS slice semantics", async () => {
        expect(await run("  hi\uFEFF ", "trim")).toBe("hi");
        expect(await run("7", "pad_left", [3, "0"])).toBe("007");
        expect(await run("7", "pad_right", [3, "."])).toBe("7..");
        expect(await run("a\u{1F600}b", "substring", [0, 3])).toBe("a\u{1F600}");
        expect(await run("abcdef", "substring", [-3])).toBe("def");
        expect(await run("12345678", "mask", [4, 4])).toBe("********");
        expect(await run("12345678", "mask", [2, 2])).toBe("12****78");
    });

    test("phone and Arabic helpers match the guard normaliser", async () => {
        expect(await run("٠٩١٢٣٤٥٦٧٨", "arabic_digits_to_ascii")).toBe("0912345678");
        expect(await run("0912345678", "phone_normalize", ["E164"])).toBe("+218912345678");
        expect(await run("+218 91 234 5678", "phone_normalize", ["LOCAL_09"])).toBe("0912345678");
        expect(await run("912345678", "phone_normalize", ["INTL_218"])).toBe("218912345678");
        expect((await applyTransforms("123", [{ op: "phone_normalize", args: ["E164"] }])).error).toMatch(
            /cannot be normalized/,
        );
    });

    test("JSON object helpers sort keys by UTF-16 and join pairs", async () => {
        expect(await run('{"b":1,"a":2}', "sort_keys")).toBe('{"a":2,"b":1}');
        expect(await run('{"b":{"z":1,"a":2},"a":3}', "sort_keys")).toBe('{"a":3,"b":{"a":2,"z":1}}');
        expect(await run('{"b":"2","a":"1"}', "values_only")).toBe('["2","1"]');
        expect(await run('{"b":"2","a":"1"}', "join_pairs", ["=", "&"])).toBe("a=1&b=2");
        expect((await applyTransforms("not json", [{ op: "sort_keys", args: [] }])).error).toMatch(/not JSON/);
    });

    test("template, concat and prepend", async () => {
        expect(await run("100.000", "template", ["{value}-{currency}", "currency=LYD"])).toBe("100.000-LYD");
        expect(await run("100", "concat", ["", " LYD"])).toBe("100 LYD");
        expect(await run("REF-1", "prepend", ["PL-"])).toBe("PL-REF-1");
    });

    test("date helpers use the replaced token order and a fixed timezone", async () => {
        expect(await run("2026-12-03T14:05:06.000Z", "format_date", ["YYYY-MM-DD HH:mm:ss", "Africa/Tripoli"])).toBe(
            "2026-12-03 16:05:06",
        );
        const epoch = Date.parse("2026-12-03T00:00:00.000Z") / 1000;
        expect(await run("2026-12-03T00:00:00.000Z", "epoch_seconds")).toBe(String(epoch));
        expect(await run("2026-12-03T00:00:00.000Z", "epoch_millis")).toBe(String(epoch * 1000));
    });

    test("encoding helpers and digests match the independent vectors", async () => {
        expect(await run("hello", "base64_encode")).toBe("aGVsbG8=");
        expect(await run("hello", "hex_lower")).toBe("68656c6c6f");
        expect(await run("hello", "hex_upper")).toBe("68656C6C6F");
        expect(await run("a b&c", "url_encode")).toBe("a%20b%26c");
        expect(await run("hello", "json_encode")).toBe('"hello"');
        expect(await run("<a>&'\"", "xml_escape")).toBe("&lt;a&gt;&amp;&apos;&quot;");
        expect(await run("abc", "sha256")).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        expect(await run("abc", "sha512")).toBe(
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        );
        expect(await run("abc", "hmac_sha256", ["key", "UTF8"])).toBe(
            "9c196e32dc0175f86f4b1cb89289d6619de6bee699e4c378e68309ed97a1a6ab",
        );
        expect(await run("abc", "hmac_sha512", ["key", "UTF8"])).toBe(
            "3926a207c8c42b0c41792cbd3e1a1aaaf5f7a25704f62dfc939c4987dd7ce060009c5bb1c2447355b3216f10b537e9afa7b64a4e5391b0d631172d07939e087a",
        );
    });

    test("random helpers have the requested shape", async () => {
        expect(await run("", "numeric_random", [6])).toMatch(/^[0-9]{6}$/);
        expect(await run("", "uuid")).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    });

    test("RSA signs and a public key verifies the signature", async () => {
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
        const result = await applyTransforms("amount=10", [{ op: "rsa_sha256_sign", args: [pem] }]);
        expect(result.error).toBeUndefined();
        const signature = Uint8Array.from(globalThis.atob(result.value), (character) => character.charCodeAt(0));
        const verified = await globalThis.crypto.subtle.verify(
            "RSASSA-PKCS1-v1_5",
            pair.publicKey,
            signature as unknown as BufferSource,
            new TextEncoder().encode("amount=10") as unknown as BufferSource,
        );
        expect(verified).toBe(true);
    });
});

describe("multi-step pipelines", () => {
    test("each step receives the previous value and the trace is recorded", async () => {
        const result = await applyTransforms("100.000", [
            { op: "scale", args: [1000] },
            { op: "format_decimal", args: [2] },
            { op: "concat", args: [" LYD"] },
            { op: "trim" },
        ]);
        expect(result.error).toBeUndefined();
        expect(result.value).toBe("100000.00 LYD");
        expect(result.steps.map((step) => step.value)).toEqual(["100000", "100000.00", "100000.00 LYD", "100000.00 LYD"]);
    });

    test("a failing step stops the pipeline and keeps the completed steps", async () => {
        const result = await applyTransforms("100", [
            { op: "scale", args: [2] },
            { op: "DIV_DECIMAL", args: ["0", 2] },
            { op: "concat", args: ["never"] },
        ]);
        expect(result.error).toMatch(/cannot be zero/);
        expect(result.value).toBe("200");
        expect(result.steps).toHaveLength(1);
    });

    test("unknown operations are refused before execution", async () => {
        const result = await applyTransforms("100", [{ op: "eval", args: [] }]);
        expect(result.error).toMatch(/Unknown operation/);
        expect(result.steps).toHaveLength(0);
    });
});
