#!/usr/bin/env bun
/**
 * Provider contract documentation generator.
 *
 * Usage:
 *   bun scripts/provider-contracts/build.ts          # validate manifests + write docs/providers/**
 *   bun scripts/provider-contracts/build.ts --check  # validate + fail if generated output drifts
 *
 * Source of truth: `provider-contracts/<provider>/<version>/manifest.json`
 * Outputs:         `docs/providers/INDEX.md` and `docs/providers/<provider>/<version>/*`
 *
 * This script does not edit the manifests and does not touch runtime code or database state.
 */
import {
    existsSync,
    mkdirSync,
    readdirSync,
    readFileSync,
    rmdirSync,
    unlinkSync,
    writeFileSync,
} from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { loadBlueprintCoverage, loadRuntimeDescriptors } from "./catalog";
import { renderAll } from "./render";
import type { ManifestFile, ProviderManifest } from "./types";
import { validateManifest, validateManifestSet } from "./validate";

const ROOT = resolve(import.meta.dirname, "..", "..");
const CONTRACTS_DIR = join(ROOT, "provider-contracts");
const DOCS_ROOT = join(ROOT, "docs/providers");

const args = process.argv.slice(2);
if (args.includes("--help") || args.includes("-h")) {
    console.log(`Usage: bun scripts/provider-contracts/build.ts [--check]

  (no flag)  validate provider-contracts manifests and write docs/providers/**
  --check    validate manifests and fail when generated docs differ from disk
  --help     show this help`);
    process.exit(0);
}
const unknown = args.filter((arg) => arg !== "--check");
if (unknown.length > 0) {
    console.error(`[provider-contracts] unknown argument(s): ${unknown.join(", ")}`);
    process.exit(2);
}
const CHECK = args.includes("--check");

const posix = (path: string): string => path.split(sep).join("/");
const toRepoPath = (absolutePath: string): string => posix(relative(ROOT, absolutePath));

function loadManifestFiles(): { files: ManifestFile[]; issues: string[] } {
    const issues: string[] = [];
    const files: ManifestFile[] = [];
    if (!existsSync(CONTRACTS_DIR)) {
        return { files, issues: ["provider-contracts/: directory does not exist"] };
    }
    const providerDirs = readdirSync(CONTRACTS_DIR, { withFileTypes: true })
        .filter((entry) => entry.isDirectory() && !entry.name.startsWith(".") && entry.name !== "schema")
        .map((entry) => entry.name)
        .sort();
    for (const providerDir of providerDirs) {
        const providerPath = join(CONTRACTS_DIR, providerDir);
        const versionDirs = readdirSync(providerPath, { withFileTypes: true })
            .filter((entry) => entry.isDirectory() && /^v\d+$/.test(entry.name))
            .map((entry) => entry.name)
            .sort();
        if (versionDirs.length === 0) {
            issues.push(`provider-contracts/${providerDir}: no versioned directory (expected v1/manifest.json)`);
            continue;
        }
        for (const versionDir of versionDirs) {
            const manifestPath = join(providerPath, versionDir, "manifest.json");
            if (!existsSync(manifestPath)) {
                issues.push(`provider-contracts/${providerDir}/${versionDir}: missing manifest.json`);
                continue;
            }
            let parsed: unknown;
            try {
                parsed = JSON.parse(readFileSync(manifestPath, "utf8"));
            } catch (error) {
                issues.push(
                    `provider-contracts/${providerDir}/${versionDir}/manifest.json: invalid JSON (${(error as Error).message})`,
                );
                continue;
            }
            const manifestIssues = validateManifest(parsed, {
                expectedCode: providerDir,
                expectedContractVersion: versionDir,
            });
            for (const issue of manifestIssues) {
                issues.push(`provider-contracts/${providerDir}/${versionDir}/manifest.json: ${issue}`);
            }
            if (manifestIssues.length === 0) {
                files.push({
                    code: providerDir,
                    contractVersion: versionDir,
                    relativePath: `provider-contracts/${providerDir}/${versionDir}/manifest.json`,
                    manifest: parsed as ProviderManifest,
                });
            }
        }
    }
    return { files, issues };
}

function walkFiles(directory: string): string[] {
    if (!existsSync(directory)) return [];
    const output: string[] = [];
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
        const path = join(directory, entry.name);
        if (entry.isDirectory()) output.push(...walkFiles(path));
        else if (entry.isFile()) output.push(path);
    }
    return output.sort();
}

function main(): void {
    const { files, issues: loadIssues } = loadManifestFiles();
    const issues = [...loadIssues];
    if (files.length > 0 && loadIssues.length === 0) {
        const { descriptors, source } = loadRuntimeDescriptors(ROOT);
        const blueprints = loadBlueprintCoverage(ROOT);
        issues.push(...validateManifestSet(files, descriptors, blueprints));
        if (issues.length > 0) {
            console.error(`[provider-contracts] validation failed with ${issues.length} issue(s):`);
            for (const issue of issues) console.error(`  - ${issue}`);
            process.exit(1);
        }
        const expected = renderAll(files.map((entry) => entry.manifest));
        const expectedPaths = new Set(expected.keys());

        const existing = walkFiles(DOCS_ROOT).map(toRepoPath);
        const existingSet = new Set(existing);
        const missing: string[] = [];
        const stale: string[] = [];
        const unexpected: string[] = [];
        for (const [path, content] of expected) {
            const absolute = join(ROOT, path);
            if (!existsSync(absolute)) {
                missing.push(path);
                continue;
            }
            const current = readFileSync(absolute, "utf8");
            if (current !== content) stale.push(path);
        }
        for (const path of existing) {
            if (!expectedPaths.has(path)) unexpected.push(path);
        }

        if (CHECK) {
            if (missing.length > 0 || stale.length > 0 || unexpected.length > 0) {
                console.error("[provider-contracts] generated documentation is out of date:");
                for (const path of missing) console.error(`  missing:    ${path}`);
                for (const path of stale) console.error(`  stale:      ${path}`);
                for (const path of unexpected) console.error(`  unexpected: ${path}`);
                console.error("Run: bun scripts/provider-contracts/build.ts");
                process.exit(1);
            }
            console.log(
                `[provider-contracts] ok: ${files.length} manifests validated against ${descriptors.length} runtime descriptor(s) (${source}) and ${blueprints.length} blueprint gateway(s); ${expected.size} generated files up to date.`,
            );
            return;
        }

        let written = 0;
        for (const [path, content] of expected) {
            const absolute = join(ROOT, path);
            mkdirSync(dirname(absolute), { recursive: true });
            if (!existingSet.has(path) || readFileSync(absolute, "utf8") !== content) {
                writeFileSync(absolute, content, "utf8");
                written += 1;
            }
        }
        let removed = 0;
        for (const path of unexpected) {
            unlinkSync(join(ROOT, path));
            removed += 1;
        }
        // Remove directories left empty after stale-file cleanup (deepest first).
        const directories = new Set<string>();
        const collectDirectories = (directory: string): void => {
            if (!existsSync(directory)) return;
            for (const entry of readdirSync(directory, { withFileTypes: true })) {
                if (entry.isDirectory()) {
                    const child = join(directory, entry.name);
                    collectDirectories(child);
                    directories.add(child);
                }
            }
        };
        collectDirectories(DOCS_ROOT);
        for (const directory of [...directories].sort((left, right) => right.length - left.length)) {
            if (readdirSync(directory).length === 0) rmdirSync(directory);
        }
        console.log(
            `[provider-contracts] validated ${files.length} manifests against ${descriptors.length} runtime descriptor(s) (${source}) and ${blueprints.length} blueprint gateway(s).`,
        );
        console.log(
            `[provider-contracts] wrote ${written} of ${expected.size} generated files under docs/providers/ (${removed} stale file(s) removed).`,
        );
        return;
    }

    // No manifests or load issues: report them consistently.
    if (issues.length === 0) issues.push("provider-contracts: no provider manifests found");
    console.error(`[provider-contracts] validation failed with ${issues.length} issue(s):`);
    for (const issue of issues) console.error(`  - ${issue}`);
    process.exit(1);
}

main();
