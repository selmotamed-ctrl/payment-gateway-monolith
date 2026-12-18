/**
 * Runtime descriptor + production blueprint readers used to prove manifest coverage.
 *
 * The Fake Rails descriptor catalogue lives in `fake-rails-rs/src/chaos.rs` (consumed by
 * `rails.rs`). The tooling parses that runtime table fail-closed (missing or malformed entries
 * throw) and requires a manifest for every descriptor family.
 */
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { BlueprintGatewayCoverage, RuntimeDescriptor } from "./types";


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
    source: "rust";
} {
    const path = join(repoRoot, "backend-rs/bins/fake-rails-rs/src/chaos.rs");
    if (!existsSync(path)) {
        throw new Error(`provider-contracts: runtime descriptor source missing at ${path}`);
    }
    const source = readFileSync(path, "utf8");
    const staticStart = source.indexOf("pub static RAIL_DESCRIPTORS");
    if (staticStart === -1) {
        throw new Error("provider-contracts: chaos.rs has no `pub static RAIL_DESCRIPTORS` table");
    }
    const assignment = source.indexOf("=", staticStart);
    const arrayStart = source.indexOf("[", assignment);
    if (assignment === -1 || arrayStart === -1) {
        throw new Error("provider-contracts: RAIL_DESCRIPTORS table could not be parsed");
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
    if (arrayEnd === -1) {
        throw new Error("provider-contracts: RAIL_DESCRIPTORS array is unterminated");
    }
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
        if (!railCode || !gatewayCode || !name) {
            throw new Error("provider-contracts: malformed RailDescriptor entry in chaos.rs");
        }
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
        throw new Error("provider-contracts: RAIL_DESCRIPTORS is empty");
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
