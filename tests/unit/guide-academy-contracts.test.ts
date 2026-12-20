import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

// The UAT catalog is pure data (type-only imports); importing it keeps the counts honest
// instead of duplicating magic numbers from the README.
import {
    ALL_STEPS,
    DATA_LAB_ACTIONS,
    EVOLUTION_COVERAGE,
    KNOWN_BUGS,
    PORTAL_ROUTE_COVERAGE,
    STEP_BY_ID,
    STORY_ACTS,
    getCatalogSummary,
} from "../../uat-studio/catalog/index";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (rel: string): string => readFileSync(join(REPO_ROOT, rel), "utf8");
const readJson = <T>(rel: string): T => JSON.parse(read(rel)) as T;

const GUIDE_DIR = join(REPO_ROOT, "admin-front/src/content/guide/generated");
const ACADEMY_DIR = join(REPO_ROOT, "admin-front/src/content/academy/generated");

interface Article {
    id: string;
    book: number;
    title: string;
    body: string;
    plainText: string;
}

const guideArticles = readJson<Article[]>("admin-front/src/content/guide/generated/articles.en.json");
const guideArabic = readJson<Article[]>("admin-front/src/content/guide/generated/articles.ar.json");
const guideMeta = readJson<{
    counts: Record<string, number>;
    translations: { ar: { articles: number; overlaySha256: string } };
}>("admin-front/src/content/guide/generated/meta.json");
const academyMeta = readJson<{ counts: Record<string, number> }>(
    "admin-front/src/content/academy/generated/meta.json",
);
const academyModules = readJson<Array<{ id: string; lessonIds: string[]; labIds: string[] }>>(
    "admin-front/src/content/academy/generated/modules.json",
);
const academyLabs = readJson<Array<{ id: string; module: string }>>(
    "admin-front/src/content/academy/generated/labs.en.json",
);
const academyDrills = readJson<Array<{ id: string }>>(
    "admin-front/src/content/academy/generated/drills.en.json",
);

const jsonFilesIn = (dir: string): string[] =>
    readdirSync(dir)
        .filter((name) => name.endsWith(".json"))
        .sort();

describe("Finalized Guide, Academy and UAT catalogue contracts", () => {
    test("Guide counts are 15 books / 148 articles / 173 terms / 27 cards / 36 situations / 75 answers / 33 screens / 140 edge cases", () => {
        expect(guideMeta.counts).toMatchObject({
            books: 15,
            articles: 148,
            glossaryTerms: 173,
            safeguardCards: 27,
            safeguardChecklistItems: 123,
            situations: 36,
            readingPaths: 8,
            quickAnswers: 75,
            dataBlocks: 3,
            contextMapScreens: 33,
            errorCodes: 19,
            edgeCases: 140,
        });
        expect(guideArticles).toHaveLength(148);
        expect(new Set(guideArticles.map((article) => article.id)).size).toBe(148);

        // Book 14 is the Evolution book with ten articles.
        const evolutionArticles = guideArticles.filter((article) => article.book === 14);
        expect(evolutionArticles).toHaveLength(10);
        expect(evolutionArticles.map((article) => article.id)).toEqual(
            Array.from({ length: 10 }, (_, index) => `b14-${String(index + 1).padStart(2, "0")}`),
        );
        expect(evolutionArticles.map((article) => article.title).join("\n")).toMatch(/Configuration|Feature flags|Workers/i);
    });

    test("the Arabic overlay set is complete (148/148), localized, and the reader loads it", () => {
        expect(guideMeta.translations.ar.articles).toBe(148);
        expect(guideArabic).toHaveLength(148);
        expect(new Set(guideArabic.map((article) => article.id))).toEqual(
            new Set(guideArticles.map((article) => article.id)),
        );
        for (const article of guideArabic) {
            expect(
                /[\u0600-\u06FF]/.test(`${article.title}\n${article.body}\n${article.plainText}`),
                `${article.id} must carry an Arabic overlay`,
            ).toBe(true);
        }

        const index = read("admin-front/src/content/guide/index.ts");
        expect(index).toContain("loadArticles");
        expect(index).toContain("loadGuideArticleSet");
        expect(index).toContain("isArticleTranslated");
        const page = read("admin-front/src/pages/guide/article.tsx");
        expect(page).toContain("loadGuideArticleSet(isArabic.value)");
    });

    test("Academy counts are 12 modules / 58 lessons / 116 checks / 242 exam questions / 18 labs / 104 tasks / 13 drills", () => {
        expect(academyMeta.counts).toMatchObject({
            tracks: 8,
            modules: 12,
            lessons: 58,
            lessonChecks: 116,
            examPoolQuestions: 242,
            examPoolSingle: 227,
            examPoolNumber: 13,
            examPoolOrder: 2,
            criticalExamPoolQuestions: 49,
            labs: 18,
            labTasks: 104,
            exams: 8,
            drills: 13,
            pages: 7,
        });
        expect(academyModules).toHaveLength(12);

        // Module m11 is the Evolution theory and has its own labs and drills.
        const evolution = academyModules.find((module) => module.id === "m11");
        expect(evolution).toBeDefined();
        expect(evolution?.lessonIds).toHaveLength(7);
        expect(evolution?.labIds).toHaveLength(2);
        const evolutionLabs = academyLabs.filter((lab) => lab.module === "m11");
        expect(evolutionLabs.map((lab) => lab.id)).toEqual([
            "lab-evolution-config",
            "lab-evolution-ops",
        ]);
        const evolutionDrills = new Set(academyDrills.map((drill) => drill.id));
        expect(evolutionDrills.has("drill-evolution-flag-rollout")).toBe(true);
        expect(evolutionDrills.has("drill-evolution-worker-pause")).toBe(true);

        const examBank = readJson<{ questions: unknown[]; blueprints: unknown[] }>(
            "backend-rs/content/academy/exam-bank.json",
        );
        expect(examBank.questions).toHaveLength(242);
        expect(examBank.blueprints).toHaveLength(8);
    });

    test("generated Guide/Academy contain no retired TypeScript/PM2 operational claims but keep the real mTLS CN names", () => {
        for (const dir of [GUIDE_DIR, ACADEMY_DIR]) {
            for (const name of jsonFilesIn(dir)) {
                const content = readFileSync(join(dir, name), "utf8");
                expect(content.toLowerCase(), `${name} still references the retired core-back paths`).not.toContain(
                    "core-back",
                );
                // `there is no PM2` is a correct current statement; commands are not.
                expect(content, `${name} still teaches a PM2 command`).not.toMatch(
                    /\bpm2\s+(start|stop|restart|reload|delete|list|logs|save|status|monit)\b/i,
                );
            }
        }

        const guideText = guideArticles.map((article) => article.body).join("\n");
        expect(guideText).toContain("core-rs");
        expect(guideText).toContain("admin-back");
        expect(guideText).toContain("merchant-back");
        expect(guideText).toContain("checkout-back");
        expect(guideText).toContain("Do not rename them");

        // Fake Rails + Sandbox redesign content truth.
        expect(guideText).toContain("EMULATED_FAKE_RAILS");
        expect(guideText).toContain("OFFICIAL_PROVIDER");
        expect(guideText).toContain("TESTING_SERVER_ATTESTATION");
        expect(guideText).toContain("seed sandbox-providers");
        expect(guideText).toContain("never truncates");
        expect(guideText).not.toContain("Fake Rails must **never run in a production deployment**");
        expect(guideText).not.toContain("A production deployment refuses to enable it");
        expect(guideText).not.toContain("truncates those tables");

        const academyLessons = readJson<Array<{ id: string; body: string }>>(
            "admin-front/src/content/academy/generated/lessons.en.json",
        );
        const academyText = academyLessons.map((lesson) => lesson.body).join("\n");
        expect(academyText).toContain("core-rs");
        expect(academyText).toContain("there is no PM2");
        expect(academyText).toContain("EMULATED_FAKE_RAILS");
        expect(academyText).toContain("seed sandbox-providers");
        expect(academyText).not.toContain("never runs in production");
        expect(academyText).not.toContain("Fake Rails must never run in production");
    });

    test("the mTLS CN table matches the certificate identities the generated content warns about", () => {
        const mtls = read("backend-rs/crates/pg-mtls/src/lib.rs");
        const tableStart = mtls.indexOf("pub fn allowed_channel_cns");
        const table = mtls.slice(tableStart, tableStart + 1_600);
        expect(table).toContain('Some(&["merchant-back", "admin-back"])');
        expect(table).toContain('Some(&["admin-back"])');
        expect(table).toContain('Some(&["merchant-back"])');
        expect(table).toContain('Some(&["checkout-back"])');
        // Unknown `/internal/*` routes fail closed.
        expect(table).toContain("Some(&[])");
    });

    test("UAT Studio is the 18-act / 80-step / 550-check / 145-route / 27-action / 9-Evolution catalogue", () => {
        const summary = getCatalogSummary();
        expect(summary.totalActs).toBe(18);
        expect(summary.totalSteps).toBe(80);
        expect(summary.totalChecks).toBe(550);
        expect(summary.totalRoutes).toBe(145);
        expect(summary.totalDataActions).toBe(27);
        expect(summary.totalEvolutionFeatures).toBe(9);

        expect(STORY_ACTS).toHaveLength(18);
        expect(ALL_STEPS).toHaveLength(80);
        expect(PORTAL_ROUTE_COVERAGE).toHaveLength(145);
        expect(DATA_LAB_ACTIONS).toHaveLength(27);
        expect(EVOLUTION_COVERAGE).toHaveLength(9);

        // Fake Rails + Sandbox redesign truth: no retired paths, fixed-bug claims, or stale mirror count.
        const uatText = JSON.stringify(STORY_ACTS);
        expect(uatText).not.toContain("/portal/auth/");
        expect(uatText).not.toContain("/portal/chaos");
        expect(uatText).not.toContain("BUG-09");
        expect(uatText).not.toContain("34-route");
        expect(uatText).toContain("EMULATED_FAKE_RAILS");
        expect(uatText).toContain("OFFICIAL_PROVIDER");
        expect(uatText).toContain("TESTING_SERVER_ATTESTATION");
        expect(uatText).toContain("provider-contracts");
        expect(KNOWN_BUGS.map((bug) => bug.id)).not.toContain("BUG-09");
        const fakeRailsStep = STEP_BY_ID.get("act03-s03");
        expect(fakeRailsStep?.apis).toContain("POST /portal-api/auth/login (Fake Rails)");
        expect(fakeRailsStep?.knownBugIds ?? []).toEqual([]);
        expect(JSON.stringify(fakeRailsStep)).not.toContain("BUG-09");

        const integrationAct = STORY_ACTS.find((act) => act.id === "act-07");
        expect(integrationAct).toBeDefined();
        expect(integrationAct?.number).toBe(7);
        expect(integrationAct?.steps).toHaveLength(10);

        const act16 = STORY_ACTS.find((act) => act.id === "act-16");
        expect(act16).toBeDefined();
        expect(act16?.number).toBe(16);
        expect(ALL_STEPS.filter((step) => step.actId === "act-16").length).toBe(act16?.steps.length);

        // Evolution coverage points at real Act 16 steps and real Data Lab actions.
        const stepIds = new Set(ALL_STEPS.map((step) => step.id));
        const actionIds = new Set(DATA_LAB_ACTIONS.map((action) => action.id));
        for (const feature of EVOLUTION_COVERAGE) {
            expect(feature.stepIds.length).toBeGreaterThan(0);
            for (const stepId of feature.stepIds) {
                expect(stepIds.has(stepId), `${feature.feature} references ${stepId}`).toBe(true);
            }
        }
        expect(EVOLUTION_COVERAGE.some((feature) => feature.stepIds.includes("act16-s01"))).toBe(true);
        for (const feature of EVOLUTION_COVERAGE) {
            expect(feature.dataActionIds.length).toBeGreaterThan(0);
            for (const actionId of feature.dataActionIds) {
                expect(actionIds.has(actionId), `${feature.feature} references ${actionId}`).toBe(true);
            }
        }
    });
});
