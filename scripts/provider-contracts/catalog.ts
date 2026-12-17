/**
 * Runtime descriptor + production blueprint readers used to prove manifest coverage.
 *
 * The Fake Rails descriptor catalogue lives in `fake-rails-rs/src/chaos.rs` (consumed by
 * `rails.rs`). The tooling extracts it when present and falls back to the committed 20-family
 * catalogue if the Rust source is being refactored. Either way a manifest is required for every
 * descriptor family.
 */
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { BlueprintGatewayCoverage, RuntimeDescriptor } from "./types";

export const FALLBACK_DESCRIPTORS: RuntimeDescriptor[] = [
    {
        railCode: "edfali",
        gatewayCode: "edfali",
        name: "Edfali",
        collectionModes: ["OTP_PULL"],
        aliases: ["edfali"],
        defaultOtp: "1234",
        otpLength: 4,
    },
    {
        railCode: "sadad",
        gatewayCode: "sadad",
        name: "Sadad",
        collectionModes: ["OTP_PULL"],
        aliases: ["sadad"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "mobicash",
        gatewayCode: "mobicash",
        name: "MobiCash",
        collectionModes: ["OTP_PULL", "QR_DISPLAY"],
        aliases: ["mobicash"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "moamalat",
        gatewayCode: "moamalat",
        name: "Moamalat NPG",
        collectionModes: ["EMBEDDED", "REDIRECT"],
        aliases: ["moamalat", "moamalat_card"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "ly_pay",
        gatewayCode: "cbl_lypay",
        name: "CBL LYPay",
        collectionModes: ["QR_DISPLAY", "PUSH_APPROVAL"],
        aliases: ["ly_pay", "lypay", "cbl_lypay"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "onepay",
        gatewayCode: "onepay",
        name: "OnePay",
        collectionModes: ["QR_DISPLAY", "PAY_CODE", "OTP_PULL"],
        aliases: ["onepay"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "tlync",
        gatewayCode: "tlync",
        name: "Tadawul T-LYNC",
        collectionModes: ["REDIRECT"],
        aliases: ["tlync"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "mypay",
        gatewayCode: "mypay",
        name: "MyPay",
        collectionModes: ["REDIRECT"],
        aliases: ["mypay"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "dpay",
        gatewayCode: "dpay",
        name: "DPay",
        collectionModes: ["REDIRECT", "OTP_PULL", "EMBEDDED"],
        aliases: ["dpay"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "plutu",
        gatewayCode: "plutu",
        name: "Plutu",
        collectionModes: ["OTP_PULL", "REDIRECT"],
        aliases: ["plutu"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "yussor_pay",
        gatewayCode: "yussor",
        name: "Yussor Pay",
        collectionModes: ["HYBRID", "OTP_PULL", "QR_DISPLAY", "PAY_CODE"],
        aliases: ["yussor_pay", "yussor"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "sahara_pay",
        gatewayCode: "sahara",
        name: "Sahara Pay",
        collectionModes: ["HYBRID", "OTP_PULL", "QR_DISPLAY", "PAY_CODE"],
        aliases: ["sahara_pay", "sahara"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "masrefy_pay",
        gatewayCode: "masrefy",
        name: "Masrefy Pay",
        collectionModes: ["HYBRID", "OTP_PULL", "QR_DISPLAY", "PAY_CODE"],
        aliases: ["masrefy_pay", "masrefy"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "hawelli",
        gatewayCode: "hawelli",
        name: "Hawelli",
        collectionModes: ["PUSH_APPROVAL", "QR_DISPLAY", "OTP_PULL", "DEEP_LINK"],
        aliases: ["hawelli"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "gpay_libya",
        gatewayCode: "gpay_libya",
        name: "GPay Libya",
        collectionModes: ["PUSH_APPROVAL", "QR_DISPLAY", "OTP_PULL", "DEEP_LINK"],
        aliases: ["gpay_libya", "gpay"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "numo_pay",
        gatewayCode: "numo_pay",
        name: "Numo Pay",
        collectionModes: ["PUSH_APPROVAL", "QR_DISPLAY", "OTP_PULL", "DEEP_LINK"],
        aliases: ["numo_pay", "numo"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "libyana",
        gatewayCode: "libyana",
        name: "Libyana",
        collectionModes: ["PUSH_APPROVAL", "QR_DISPLAY", "OTP_PULL", "DEEP_LINK"],
        aliases: ["libyana"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "mpgs",
        gatewayCode: "mpgs",
        name: "MPGS (Visa/Mastercard)",
        collectionModes: ["EMBEDDED", "REDIRECT"],
        aliases: ["mpgs"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "evopay",
        gatewayCode: "evo_pay",
        name: "Evo Pay",
        collectionModes: ["QR_DISPLAY", "PUSH_APPROVAL"],
        aliases: ["evopay", "evo_pay"],
        defaultOtp: "123456",
        otpLength: 6,
    },
    {
        railCode: "neompay",
        gatewayCode: "neompay",
        name: "NeomPay",
        collectionModes: ["HYBRID"],
        aliases: ["neompay", "neompay_wallet"],
        defaultOtp: "123456",
        otpLength: 6,
    },
];

const stringArray = (source: string, name: string): string[] => {
    const match = new RegExp(`${name}:\\s*&\\[([^\\]]*)\\]`).exec(source);
    if (!match) return [];
    return [...match[1].matchAll(/"([^"]+)"/g)].map((entry) => entry[1]);
};

const extractBlocks = (source: string, opener: string, closer: string): string[] => {
    const blocks: string[] = [];
    let index = 0;
    while (index < source.length) {
        const start = source.indexOf(opener, index);
        if (start === -1) break;
        let depth = 1;
        let cursor = start + opener.length;
        let end = -1;
        while (cursor < source.length) {
            if (source.startsWith(opener, cursor)) {
                depth += 1;
                cursor += opener.length;
                continue;
            }
            if (source[cursor] === closer) {
                depth -= 1;
                if (depth === 0) {
                    end = cursor;
                    break;
                }
            }
            cursor += 1;
        }
        if (end === -1) break;
        blocks.push(source.slice(start, end + 1));
        index = end + 1;
    }
    return blocks;
};

/**
 * Parses `RAIL_DESCRIPTORS` in `fake-rails-rs/src/chaos.rs`. Falls back to the committed
 * catalogue if the file is absent or has been restructured (the manifests are still validated
 * against the 20 canonical families by the provider set validator).
 */
export function loadRuntimeDescriptors(repoRoot: string): {
    descriptors: RuntimeDescriptor[];
    source: "rust" | "fallback";
} {
    const path = join(repoRoot, "backend-rs/bins/fake-rails-rs/src/chaos.rs");
    if (!existsSync(path)) return { descriptors: FALLBACK_DESCRIPTORS, source: "fallback" };
    const source = readFileSync(path, "utf8");
    const staticStart = source.indexOf("pub static RAIL_DESCRIPTORS");
    if (staticStart === -1) return { descriptors: FALLBACK_DESCRIPTORS, source: "fallback" };
    const assignment = source.indexOf("=", staticStart);
    const arrayStart = source.indexOf("[", assignment);
    if (assignment === -1 || arrayStart === -1) {
        return { descriptors: FALLBACK_DESCRIPTORS, source: "fallback" };
    }
    // Locate the matching closing bracket for the descriptor array.
    let depth = 0;
    let arrayEnd = -1;
    for (let index = arrayStart; index < source.length; index += 1) {
        if (source[index] === "[") depth += 1;
        if (source[index] === "]") {
            depth -= 1;
            if (depth === 0) {
                arrayEnd = index;
                break;
            }
        }
    }
    if (arrayEnd === -1) return { descriptors: FALLBACK_DESCRIPTORS, source: "fallback" };
    const block = source.slice(arrayStart, arrayEnd + 1);
    const descriptors: RuntimeDescriptor[] = [];
    for (const entry of extractBlocks(block, "RailDescriptor", "}")) {
        const railCode = /rail_code:\s*"([^"]+)"/.exec(entry)?.[1];
        const gatewayCode = /gateway_code:\s*"([^"]+)"/.exec(entry)?.[1];
        const name = /name:\s*"([^"]+)"/.exec(entry)?.[1];
        const defaultOtp = /default_otp:\s*"([^"]+)"/.exec(entry)?.[1];
        const otpLength = Number(/otp_length:\s*(\d+)/.exec(entry)?.[1] ?? 0);
        const collectionModes = stringArray(entry, "collection_modes");
        const aliases = stringArray(entry, "aliases");
        if (!railCode || !gatewayCode || !name) continue;
        descriptors.push({
            railCode,
            gatewayCode,
            name,
            collectionModes,
            aliases,
            defaultOtp: defaultOtp ?? "",
            otpLength,
        });
    }
    if (descriptors.length === 0) {
        return { descriptors: FALLBACK_DESCRIPTORS, source: "fallback" };
    }
    return { descriptors, source: "rust" };
}

interface BlueprintCatalogue {
    catalogue?: Array<{
        key: string;
        collectionModes?: string[];
        gateways?: Array<{
            code: string;
            name: string;
            operator?: string;
            kind?: string;
            aliases?: string[];
            flows?: Array<{ railCode?: string; phase?: string }>;
        }>;
        rails?: Array<{
            code: string;
            collectionMode?: string;
            subModes?: string[];
        }>;
    }>;
}

/**
 * Reads the production blueprint catalogue and extracts one coverage record per blueprint
 * gateway (13 gateways across 7 blueprints today).
 */
export function loadBlueprintCoverage(repoRoot: string): BlueprintGatewayCoverage[] {
    const path = join(repoRoot, "backend-rs/bins/core-rs/src/seed/data/blueprints.json");
    if (!existsSync(path)) return [];
    const raw = JSON.parse(readFileSync(path, "utf8")) as BlueprintCatalogue;
    const coverage: BlueprintGatewayCoverage[] = [];
    for (const catalogue of raw.catalogue ?? []) {
        const rails = new Map((catalogue.rails ?? []).map((rail) => [rail.code, rail]));
        for (const gateway of catalogue.gateways ?? []) {
            let blueprintRailCode: string | null = null;
            for (const flow of gateway.flows ?? []) {
                if (flow.railCode && rails.has(flow.railCode)) {
                    blueprintRailCode = flow.railCode;
                    break;
                }
            }
            if (!blueprintRailCode && (catalogue.rails ?? []).length === 1) {
                blueprintRailCode = catalogue.rails![0].code;
            }
            const rail = blueprintRailCode ? rails.get(blueprintRailCode) : undefined;
            coverage.push({
                blueprintKey: catalogue.key,
                gatewayCode: gateway.code,
                gatewayName: gateway.name,
                operator: gateway.operator ?? "",
                kind: gateway.kind ?? "",
                blueprintRailCode,
                railModes: rail?.collectionMode ? [rail.collectionMode] : [],
                railSubModes: rail?.subModes ?? [],
            });
        }
    }
    return coverage;
}

export function providerCodeMatches(
    manifest: { provider: { code: string; gatewayCodes: string[]; railCode: string; aliases: string[] } },
    descriptor: RuntimeDescriptor,
): boolean {
    const { provider } = manifest;
    return (
        provider.code === descriptor.gatewayCode ||
        provider.gatewayCodes.includes(descriptor.gatewayCode) ||
        provider.railCode === descriptor.railCode ||
        provider.aliases.includes(descriptor.gatewayCode) ||
        provider.aliases.includes(descriptor.railCode)
    );
}
