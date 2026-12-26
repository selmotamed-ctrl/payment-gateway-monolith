import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";
import {
    A13_ACTIONS,
    AREAS,
    CASE_A_ACTIONS,
    CASE_B_ACTIONS,
    CHROME_AR,
    CHROME_EN,
    DATA_LAB_ACTIONS,
    HOME_CONTENT,
    HOME_PROMISES,
    HOME_WALL_CARDS,
    RECIPES,
    SCREENS,
    TERMS,
    VERIFIER_IDS,
    VERIFIER_SPECS,
    getCatalogSummary,
} from "../../uat-studio/catalog/l5/index";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const BUILD_DIR = join(REPO_ROOT, "design/16-uat-redesign/build");
const CATALOG_DIR = join(REPO_ROOT, "uat-studio/catalog/l5");
const read = (rel: string): string => readFileSync(join(REPO_ROOT, rel), "utf8");

function normCopy(input: string): string {
    return String(input)
        .replace(/\r/g, "")
        .replace(/^\s*[-*]\s+/gm, "")
        .replace(/^\s*\d+\.\s+/gm, "")
        .replace(/\*\*/g, "")
        .replace(/`/g, "")
        .replace(/[“”"]/g, "")
        .replace(/\s+/g, " ")
        .trim();
}

function splitMarkdownRow(line: string): string[] {
    const parts: string[] = [];
    let cur = "";
    let inCode = false;
    for (const ch of line) {
        if (ch === "`") {
            inCode = !inCode;
            cur += ch;
        } else if (ch === "|" && !inCode) {
            parts.push(cur.trim());
            cur = "";
        } else {
            cur += ch;
        }
    }
    parts.push(cur.trim());
    return parts;
}

function splitOutsideCode(text: string, sep: string): string[] {
    const out: string[] = [];
    let cur = "";
    let inCode = false;
    for (let i = 0; i < text.length; i += 1) {
        const ch = text[i];
        if (ch === "`") {
            inCode = !inCode;
            cur += ch;
            continue;
        }
        if (!inCode && text.startsWith(sep, i)) {
            out.push(cur.trim());
            cur = "";
            i += sep.length - 1;
            continue;
        }
        cur += ch;
    }
    out.push(cur.trim());
    return out.filter((s) => s.length > 0);
}

function stripOuterBackticks(value: string): string {
    const trimmed = value.trim();
    return trimmed.startsWith("`") && trimmed.endsWith("`") && trimmed.length >= 2
        ? trimmed.slice(1, -1).trim()
        : trimmed;
}

function splitByHeading(text: string, regex: RegExp): string[] {
    const lines = text.split(/\r?\n/);
    const parts: string[] = [];
    let current: string[] = [];
    for (const line of lines) {
        if (regex.test(line)) {
            if (current.length) parts.push(current.join("\n"));
            current = [line];
        } else if (current.length) {
            current.push(line);
        }
    }
    if (current.length) parts.push(current.join("\n"));
    return parts;
}

const FACT_LABELS: Array<[string, string]> = [
    ["Where", "where"],
    ["Do", "do"],
    ["Enter", "enter"],
    ["See", "see"],
    ["Meaning", "meaning"],
    ["If not", "ifNot"],
];
const FACT_KEYS = ["where", "do", "enter", "see", "meaning", "ifNot"] as const;

function factKey(label: string): string | null {
    return FACT_LABELS.find(([l]) => l === label)?.[1] ?? null;
}

interface ParsedAction {
    facts: Record<string, string>;
    folds: Record<string, string>;
}

function parseActionsFromSection(section: string): ParsedAction {
    const lines = section.split(/\r?\n/);
    const facts: Record<string, string> = {};
    const folds: Record<string, string> = {};
    let currentFact: string | null = null;
    let currentFold: string | null = null;
    const flush = () => {
        currentFact = null;
        currentFold = null;
    };
    for (const raw of lines) {
        const line = raw.replace(/\r$/, "");
        const factMatch = line.match(/^\s*-\s+\*\*(Where|Do|Enter|See|Meaning|If not):\*\*\s*(.*)$/);
        if (factMatch) {
            flush();
            const key = factKey(factMatch[1]);
            if (key) {
                facts[key] = factMatch[2];
                currentFact = key;
            }
            continue;
        }
        const foldMatch = line.match(/^(?:-\s+)?\*\*Fold — (How it works|Proof)([^*]*):\*\*\s*(.*)$/);
        if (foldMatch) {
            flush();
            const key = foldMatch[1] === "How it works" ? "howItWorks" : "proof";
            folds[key] = foldMatch[3];
            currentFold = key;
            continue;
        }
        if (line.trim() === "") {
            flush();
            continue;
        }
        if (line.startsWith("**Obstacles for this action:**")) {
            flush();
            continue;
        }
        if (/^(?:#{1,6}\s|\*\*Action\s+\d+|\*\*Read-only verification\*\*|\*\*Step\s|---)/.test(line)) {
            flush();
            continue;
        }
        if (currentFact) {
            facts[currentFact] = `${facts[currentFact]} ${line.trim()}`;
            continue;
        }
        if (currentFold) {
            folds[currentFold] = `${folds[currentFold]} ${line.trim()}`;
        }
    }
    return { facts, folds };
}

function extractPerActionObstacles(section: string): string[] | null {
    const lines = section.split(/\r?\n/);
    const start = lines.findIndex((line) => line.startsWith("**Obstacles for this action:**"));
    if (start < 0) return null;
    const out: string[] = [];
    for (let i = start + 1; i < lines.length; i += 1) {
        const line = lines[i];
        if (line.startsWith("**") || line.startsWith("#") || line.startsWith("---")) break;
        const match = line.match(/^\s*-\s+(.*)$/);
        if (match) out.push(normCopy(match[1]));
    }
    return out.filter(Boolean);
}

const nonEmpty = (value: unknown): boolean => typeof value === "string" && value.trim().length > 0;

function assertActionBlock(action: any, label: string): void {
    expect(nonEmpty(action?.id), `${label}.id`).toBe(true);
    expect(nonEmpty(action?.title), `${label}.title`).toBe(true);
    for (const key of FACT_KEYS) {
        expect(nonEmpty(action?.facts?.[key]), `${label}.facts.${key}`).toBe(true);
    }
    expect(Array.isArray(action?.folds), `${label}.folds array`).toBe(true);
    expect(action.folds).toHaveLength(2);
    expect(action.folds.map((f: any) => f.key)).toEqual(["howItWorks", "proof"]);
    expect(action.folds.map((f: any) => f.title)).toEqual(["How it works", "Proof"]);
    expect(action.folds.every((f: any) => nonEmpty(f.body))).toBe(true);
    expect(Array.isArray(action?.obstacles), `${label}.obstacles array`).toBe(true);
    expect(action.obstacles.every(nonEmpty), `${label}.obstacles strings`).toBe(true);
    expect(Array.isArray(action?.verifierIds), `${label}.verifierIds array`).toBe(true);
}

const EXPECTED_VERIFIER_IDS = [
    "a13-backup-overview",
    "a13-delta-status",
    "a13-limits",
    "a13-restore-drill",
    "a13-vault-controls",
    "a13-vault-summary",
    "area-a01-jobs-outbox",
    "area-a02-routes",
    "area-a03-merchants",
    "area-a04-pay-summary",
    "area-a05-transactions",
    "area-a06-journal-entry",
    "area-a07-cashouts",
    "area-a08-approvals",
    "area-a09-aml-queue",
    "area-a10-aml-reports",
    "area-a11-operator-cases",
    "area-a12-fake-rails",
    "area-a14-platform-settings",
    "area-a15-users",
    "area-a16-communication",
    "area-a17-portals",
    "area-a18-guide",
    "case-a-bank-approve",
    "case-a-healthy-scenario",
    "case-a-initiate",
    "case-a-no-charge",
    "case-a-ready",
    "case-a-replay",
    "case-a-resolved",
    "case-a-timeout",
    "case-b-lookup",
    "case-b-merchant-row",
    "case-b-operator-denied",
    "case-b-reviewer-detail",
    "case-b-reviewer-list",
    "case-b-same-record",
    "datalab-case-a-ready",
    "datalab-case-b-ready",
    "datalab-credentials",
];

const ARABIC_MERCHANT_NAME = "زينب الغرياني للمواد الغذائية - مصراتة";

describe("UAT L5 Part Wall contracts (WP-16)", () => {
    test("exact 42 screen paths, titles, wall captions and next paths from data/steps.md", () => {
        expect(getCatalogSummary()).toEqual({
            screens: 42,
            steps: 18,
            areas: 18,
            actions: 3,
            verifiers: 40,
        });

        const stepsMd = read("design/16-uat-redesign/build/data/steps.md");
        const expectedScreens: Array<{
            id: string;
            path: string;
            title: string;
            wallCaption: string;
            nextPath: string | null;
        }> = [];
        let inTable = false;
        for (const line of stepsMd.split(/\r?\n/)) {
            if (line.startsWith("## Global routes")) {
                inTable = true;
                continue;
            }
            if (inTable && line.startsWith("## ")) break;
            if (!inTable || !line.startsWith("| `")) continue;
            const cells = line
                .trim()
                .replace(/^\|/, "")
                .replace(/\|$/, "")
                .split("|")
                .map((c) => c.trim());
            if (cells.length < 5) continue;
            const unh = (s: string) => s.replace(/^`|`$/g, "");
            expectedScreens.push({
                id: unh(cells[0]),
                path: unh(cells[1]),
                title: cells[2],
                wallCaption: unh(cells[3]),
                nextPath: cells[4] === "`null`" ? null : unh(cells[4]),
            });
        }
        expect(expectedScreens).toHaveLength(42);
        expect(
            SCREENS.map((s) => ({
                id: s.id,
                path: s.path,
                title: s.title,
                wallCaption: s.wallCaption,
                nextPath: s.nextPath,
            })),
        ).toEqual(expectedScreens);
        expect(new Set(SCREENS.map((s) => s.id)).size).toBe(42);
        expect(new Set(SCREENS.map((s) => s.path)).size).toBe(42);
        expect(SCREENS.every((s) => nonEmpty(s.id) && s.path.startsWith("/") && nonEmpty(s.title) && nonEmpty(s.wallCaption))).toBe(true);
    });

    test("7 Case A actions, 5 Case B steps (B0 verifierIds=[]), 6 A13 actions, 18 areas with six facts and two folds", () => {
        expect(CASE_A_ACTIONS).toHaveLength(7);
        expect(CASE_A_ACTIONS.map((a) => a.id)).toEqual(["case-a-1", "case-a-2", "case-a-3", "case-a-4", "case-a-5", "case-a-6", "case-a-7"]);
        expect(CASE_B_ACTIONS).toHaveLength(5);
        expect(CASE_B_ACTIONS.map((a) => a.id)).toEqual(["case-b-0", "case-b-1", "case-b-2", "case-b-3", "case-b-4"]);
        expect(CASE_B_ACTIONS[0].verifierIds).toEqual([]);
        expect(A13_ACTIONS).toHaveLength(6);
        expect(A13_ACTIONS.map((a) => a.id)).toEqual(["a13-1", "a13-2", "a13-3", "a13-4", "a13-5", "a13-6"]);
        expect(AREAS).toHaveLength(18);
        expect(AREAS.map((a) => a.id)).toEqual(
            Array.from({ length: 18 }, (_, i) => `A${String(i + 1).padStart(2, "0")}`),
        );

        for (const [index, action] of CASE_A_ACTIONS.entries()) assertActionBlock(action, `caseA[${index}]`);
        for (const [index, action] of CASE_B_ACTIONS.entries()) assertActionBlock(action, `caseB[${index}]`);
        for (const [index, action] of A13_ACTIONS.entries()) assertActionBlock(action, `a13[${index}]`);
        for (const area of AREAS) {
            assertActionBlock(area.firstAction, `${area.id}.firstAction`);
            expect(area.firstAction.id).toBe(`area-${area.id.toLowerCase()}-first`);
            expect(area.firstAction.obstacles).toEqual([]);
            expect(area.title).toBe(`${area.id} — ${area.wallName}`);
            expect(area.path).toBe(`/areas/${area.id}`);
            expect(area.folds).toHaveLength(2);
            expect(area.folds.map((f) => f.key)).toEqual(["howItWorks", "proof"]);
            expect(area.folds.map((f) => f.title)).toEqual(["How it works", "Proof"]);
        }
    });

    test("verifier ids are the 40 canonical unique ids; every step references an existing verifier and no ghost id", () => {
        expect(VERIFIER_IDS).toHaveLength(40);
        expect(new Set(VERIFIER_IDS).size).toBe(40);
        expect([...VERIFIER_IDS].sort()).toEqual(EXPECTED_VERIFIER_IDS);
        expect(VERIFIER_IDS).not.toContain("case-b-owner-ready");
        const verifierSet = new Set(VERIFIER_IDS);
        for (const action of [...CASE_A_ACTIONS, ...CASE_B_ACTIONS, ...A13_ACTIONS, ...AREAS.map((a) => a.firstAction)]) {
            expect(action.verifierIds.length, `${action.id} has at least one verifier or B0 none`).toBeGreaterThanOrEqual(action.id === "case-b-0" ? 0 : 1);
            for (const id of action.verifierIds) {
                expect(verifierSet.has(id), `${action.id} references existing verifier ${id}`).toBe(true);
            }
        }
        for (const area of AREAS) {
            for (const id of area.verifierIds) {
                expect(verifierSet.has(id), `${area.id} references existing verifier ${id}`).toBe(true);
            }
        }
        expect(CASE_B_ACTIONS[0].verifierIds).toHaveLength(0);
    });

    test("VERIFIER_SPECS has 40 non-empty expected lists and key Case A contracts", () => {
        expect(Object.keys(VERIFIER_SPECS)).toHaveLength(40);
        expect(Object.keys(VERIFIER_SPECS).sort()).toEqual(EXPECTED_VERIFIER_IDS);
        for (const id of EXPECTED_VERIFIER_IDS) {
            const spec = VERIFIER_SPECS[id];
            expect(Array.isArray(spec?.expected), `${id}.expected`).toBe(true);
            expect(spec.expected.length, `${id}.expected non-empty`).toBeGreaterThan(0);
            expect(spec.expected.every(nonEmpty), `${id}.expected strings`).toBe(true);
        }

        const resolvedExpected = VERIFIER_SPECS["case-a-resolved"].expected.join(" ");
        for (const fragment of [
            "GATEWAY_CLEARING debit 125.0000",
            "GATEWAY_FEE_EXPENSE debit 1.5000",
            "MERCHANT_WALLET credit 121.2500",
            "PLATFORM_INCOME credit 3.7500",
            "GATEWAY_FEE_ACCRUAL credit 1.5000",
        ]) {
            expect(resolvedExpected, `case-a-resolved expected contains ${fragment}`).toContain(fragment);
        }

        const healthyExpected = VERIFIER_SPECS["case-a-healthy-scenario"].expected.join(" ");
        expect(healthyExpected).toContain("SUBMIT weight 40");
        expect(healthyExpected).toContain("timeout-hang weight 14");

        const verifiersMd = read("design/16-uat-redesign/build/data/verifiers.md");
        const expectedFromDoc: Record<string, string[]> = {};
        let expectedMode = false;
        for (const line of verifiersMd.split(/\r?\n/)) {
            if (line.startsWith("## Case A verifiers")) expectedMode = true;
            else if (line.startsWith("## Exact")) expectedMode = false;
            if (!expectedMode || !line.startsWith("| `")) continue;
            const parts = splitMarkdownRow(line);
            if (parts.length !== 5 || !/^`[^`]+`$/.test(parts[1])) continue;
            const id = parts[1].slice(1, -1);
            if (!EXPECTED_VERIFIER_IDS.includes(id)) continue;
            const segs = splitOutsideCode(parts[3], " · ");
            expectedFromDoc[id] = segs.map((seg) => stripOuterBackticks(seg.trim())).filter((s) => s.length > 0);
        }
        expect(Object.keys(expectedFromDoc).sort()).toEqual(EXPECTED_VERIFIER_IDS);
        // Intentional post-doc refinement: area-a12-fake-rails was tightened from checking only
        // the 20-row count to asserting each of the 20 expected gateway/rail pairs exactly once.
        const approvedExpectedOverrides: Record<string, string[]> = {
            "area-a12-fake-rails": [
                "Sandbox overview reports plane SANDBOX with reference ready and 20 rails; scenarios contain each of the 20 expected gateway and rail pairs exactly once.",
            ],
        };
        for (const id of EXPECTED_VERIFIER_IDS) {
            expect(VERIFIER_SPECS[id].expected, `${id}.expected matches data/verifiers.md`).toEqual(
                approvedExpectedOverrides[id] ?? expectedFromDoc[id],
            );
        }
    });

    test("terms include every canonical term name with short meanings of 5–12 words", () => {
        expect(TERMS.length).toBeGreaterThanOrEqual(184);
        expect(new Set(TERMS.map((t) => t.term.toLowerCase())).size).toBe(TERMS.length);
        for (const term of TERMS) {
            expect(nonEmpty(term.term)).toBe(true);
            expect(nonEmpty(term.short)).toBe(true);
            expect(nonEmpty(term.full)).toBe(true);
            expect(nonEmpty(term.ref)).toBe(true);
            const words = String(term.short).trim().split(/\s+/).length;
            expect(words, `${term.term} short meaning word count 5–12 (got ${words})`).toBeGreaterThanOrEqual(5);
            expect(words, `${term.term} short meaning word count 5–12 (got ${words})`).toBeLessThanOrEqual(12);
        }

        const termsMd = read("design/16-uat-redesign/build/data/terms.md");
        const rows: Array<{ term: string; short: string; full: string; ref: string }> = [];
        for (const line of termsMd.split(/\r?\n/)) {
            if (!line.startsWith("|")) continue;
            const cells = splitMarkdownRow(line);
            if (cells.length < 6) continue;
            if (cells[1] === "Term" || /^:?-+/.test(cells[1])) continue;
            rows.push({ term: cells[1], short: cells[2], full: cells[3], ref: cells[4] });
        }
        expect(rows.length).toBe(TERMS.length);
        expect(TERMS.map((t) => normCopy(t.term))).toEqual(rows.map((r) => normCopy(r.term)));
        for (let i = 0; i < rows.length; i += 1) {
            for (const key of ["term", "short", "full", "ref"] as const) {
                expect(normCopy(TERMS[i][key]), `terms[${i}].${key}`).toBe(normCopy(rows[i][key]));
            }
        }
    });

    test("Arabic chrome keys match EN chrome keys with exact spot values", () => {
        const enKeys = Object.keys(CHROME_EN).sort();
        const arKeys = Object.keys(CHROME_AR).sort();
        expect(enKeys.length).toBeGreaterThanOrEqual(45);
        expect(arKeys).toEqual(enKeys);
        expect(enKeys.every((key) => nonEmpty(CHROME_EN[key]) && nonEmpty(CHROME_AR[key]))).toBe(true);

        expect(CHROME_EN.brand).toBe("THE PART WALL");
        expect(CHROME_AR.brand).toBe("THE PART WALL");
        expect(CHROME_EN.languageSwitch).toBe("العربية");
        expect(CHROME_AR.languageSwitch).toBe("English");
        expect(CHROME_EN.navHome).toBe("Home");
        expect(CHROME_AR.navHome).toBe("الرئيسية");
        expect(CHROME_EN.navDataLab).toBe("Data Lab");
        expect(CHROME_AR.navDataLab).toBe("مختبر البيانات");
        expect(CHROME_EN.foldHowItWorks).toBe("How it works");
        expect(CHROME_AR.foldHowItWorks).toBe("كيف يعمل");
        expect(CHROME_EN.foldProof).toBe("Proof");
        expect(CHROME_AR.foldProof).toBe("الدليل");
        expect(CHROME_EN.jumpToScreen).toBe("Jump to a screen");
        expect(CHROME_AR.jumpToScreen).toBe("انتقل إلى شاشة");
        expect(CHROME_EN.progressVisited).toBe("{visited} of {total} screens visited");
        expect(CHROME_AR.progressVisited).toBe("{visited} من {total} شاشة تمت زيارتها");
        expect(CHROME_EN.dataLabBanner).toBe("Preparation only — Data Lab never performs the behaviour under test.");
        expect(CHROME_AR.dataLabBanner).toBe("تحضير فقط — لا ينفذ مختبر البيانات السلوك محل الاختبار.");

        const arabicExceptions = new Set(["brand", "languageSwitch"]);
        for (const [key, value] of Object.entries(CHROME_AR)) {
            if (arabicExceptions.has(key)) continue;
            expect(/[\u0600-\u06FF]/.test(value), `CHROME_AR.${key} must contain Arabic characters`).toBe(true);
        }
    });

    test("catalog has no banned strings or placeholder wording", () => {
        const serialized = JSON.stringify({
            SCREENS,
            AREAS,
            CASE_A_ACTIONS,
            CASE_B_ACTIONS,
            A13_ACTIONS,
            DATA_LAB_ACTIONS,
            HOME_CONTENT,
            HOME_PROMISES,
            TERMS,
            VERIFIER_IDS,
            VERIFIER_SPECS,
            CHROME_EN,
            CHROME_AR,
            RECIPES,
        });
        const sourceFiles = readdirSync(CATALOG_DIR).filter((name) => name.endsWith(".ts")).sort();
        const source = sourceFiles.map((name) => readFileSync(join(CATALOG_DIR, name), "utf8")).join("\n");
        const combined = `${serialized}\n${source}`;

        for (const banned of [
            "RustParityStatus",
            "RUST_501",
            "RUST-501",
            "DEV-",
            "AML & Compliance",
            "localhost:5101",
            "localhost:5102",
            "localhost:5103",
            "localhost:5104",
            "TBD",
            "TODO",
            "as needed",
            "similar to",
            "to be determined",
            "[object Object]",
            "18 acts",
            "80 steps",
            "550 checks",
            "27 Data Lab",
            "RUST_DEVIATIONS",
            "case-b-owner-ready",
        ]) {
            expect(combined.includes(banned), `banned placeholder/retired string present: ${banned}`).toBe(false);
        }
        expect(/orphan[- ]sweep/i.test(combined)).toBe(false);
    });

    test("Data Lab action ids are exactly the three preparation actions", () => {
        expect(DATA_LAB_ACTIONS.map((a) => a.id)).toEqual(["prepare-case-a", "reset-case-a", "find-case-b"]);
        expect(DATA_LAB_ACTIONS[0].confirmPhrase).toBe("PREPARE CASE A");
        expect(DATA_LAB_ACTIONS[1].confirmPhrase).toBe("RESET CASE A");
        expect(DATA_LAB_ACTIONS[2].confirmPhrase).toBeNull();
        expect(DATA_LAB_ACTIONS[2].mutates).toBe(false);
        expect(DATA_LAB_ACTIONS.every((a) => nonEmpty(a.title) && nonEmpty(a.plane) && nonEmpty(a.risk) && nonEmpty(a.description) && Array.isArray(a.replaces))).toBe(true);
    });

    test("Home contains all six promises and 18 outline links", () => {
        const promises = [
            "Never charge a buyer twice for the same request.",
            "Never say “paid” when we do not know.",
            "Every dinar in the books equals every dinar out.",
            "A secret stays with the people allowed to see it.",
            "A dangerous change needs two different people, and leaves a mark forever.",
            "Nothing important is lost, forgotten or left lying at 3 a.m.",
        ];
        expect(HOME_PROMISES).toEqual(promises);
        expect(HOME_CONTENT.promises.map((p) => p.heading)).toEqual(promises);
        const allAreaIds = Array.from({ length: 18 }, (_, i) => `A${String(i + 1).padStart(2, "0")}`);
        expect(HOME_CONTENT.wallGroups.flatMap((group) => group.areas).sort()).toEqual(allAreaIds);
        expect(Object.keys(HOME_WALL_CARDS).sort()).toEqual(allAreaIds);
        for (const promise of HOME_CONTENT.promises) {
            expect(promise.links.length).toBeGreaterThan(0);
            for (const link of promise.links) expect(link.href).toMatch(/^\/areas\/A\d\d$/);
        }
    });

    test("every action folds and obstacles match the authored screens; area first actions have no obstacles", () => {
        const checkSection = (
            label: string,
            text: string,
            splitRegex: RegExp,
            catalogActions: any[],
            expectedObstacleTotal: number,
        ) => {
            const sections = splitByHeading(text, splitRegex);
            expect(sections, `${label} authored sections`).toHaveLength(catalogActions.length);
            let obstacleTotal = 0;
            for (let i = 0; i < catalogActions.length; i += 1) {
                const action = catalogActions[i];
                expect(action.folds.map((f: any) => f.key), `${label}[${i}] folds keys`).toEqual(["howItWorks", "proof"]);
                expect(action.folds.map((f: any) => f.title), `${label}[${i}] folds titles`).toEqual(["How it works", "Proof"]);

                const parsed = parseActionsFromSection(sections[i]);
                for (const key of ["howItWorks", "proof"] as const) {
                    const catalogFold = action.folds.find((f: any) => f.key === key);
                    expect(normCopy(catalogFold?.body ?? ""), `${label}[${i}].folds.${key}`).toBe(normCopy(parsed.folds[key] ?? ""));
                }
                const authoredObstacles = extractPerActionObstacles(sections[i]);
                expect(authoredObstacles, `${label}[${i}] authored **Obstacles for this action:** block`).not.toBeNull();
                const catalogObstacles = action.obstacles.map((x: string) => normCopy(x));
                expect(catalogObstacles, `${label}[${i}] obstacles`).toEqual(authoredObstacles);
                obstacleTotal += authoredObstacles?.length ?? 0;
            }
            expect(obstacleTotal, `${label} authored obstacle total`).toBe(expectedObstacleTotal);
        };

        checkSection("CASE_A_ACTIONS", read("design/16-uat-redesign/build/screens/03-case-a-walk.md"), /^## Action \d+ ·/, CASE_A_ACTIONS, 7);
        checkSection("CASE_B_ACTIONS", read("design/16-uat-redesign/build/screens/05-case-b-walk.md"), /^## Step B\d+ ·/, CASE_B_ACTIONS, 7);
        checkSection("A13_ACTIONS", read("design/16-uat-redesign/build/screens/06-a13.md"), /^\*\*Action \d+ ·/, A13_ACTIONS, 8);
        expect(AREAS.every((area) => area.firstAction.obstacles.length === 0)).toBe(true);
    });

    test("recipes R1–R8 match data/recipes.md title and six facts", () => {
        expect(RECIPES.map((r) => r.id)).toEqual(["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8"]);
        const recipesText = read("design/16-uat-redesign/build/data/recipes.md");
        const blocks = splitByHeading(recipesText, /^## R\d+ —/);
        expect(blocks).toHaveLength(8);
        for (let i = 0; i < RECIPES.length; i += 1) {
            const titleMatch = blocks[i].match(/^## R\d+ —\s*(.+)$/m);
            expect(normCopy(RECIPES[i].title), `RECIPES[${i}] title`).toBe(normCopy(titleMatch?.[1] ?? ""));
            const sourceFacts: Record<string, string> = {};
            for (const line of blocks[i].split(/\r?\n/)) {
                const match = line.match(/^\s*\d+\.\s+\*\*(Where|Do|Enter|See|Meaning|If not):\*\*\s*(.*)$/);
                if (!match) continue;
                const key = factKey(match[1]);
                if (key) sourceFacts[key] = match[2];
            }
            for (const key of FACT_KEYS) {
                expect(nonEmpty(RECIPES[i].facts[key]), `RECIPES[${i}].facts.${key}`).toBe(true);
                expect(normCopy(RECIPES[i].facts[key]), `RECIPES[${i}].facts.${key} source`).toBe(normCopy(sourceFacts[key] ?? ""));
            }
        }
    });

    test("Case B canonical merchantName is the Arabic trade name", () => {
        for (const id of ["case-b-reviewer-list", "case-b-reviewer-detail", "case-b-same-record"]) {
            expect(VERIFIER_SPECS[id].expected.join(" "), `${id} expected merchant name`).toContain(ARABIC_MERCHANT_NAME);
        }
        const caseBText = JSON.stringify(CASE_B_ACTIONS);
        expect(caseBText).toContain(ARABIC_MERCHANT_NAME);
        const source = read("uat-studio/server/verifiers/case-b.ts");
        expect(source).toContain(`const CANONICAL_MERCHANT_NAME = "${ARABIC_MERCHANT_NAME}";`);
    });
});
