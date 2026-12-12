import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const root = join(__dirname, "..", "..");

const read = (path: string): string => readFileSync(join(root, path), "utf8");

const stackedDrawers: Array<{ file: string; minimumWidth: number }> = [
    { file: "admin-front/src/pages/adjustments/index.tsx", minimumWidth: 860 },
    { file: "admin-front/src/pages/cashouts/index.tsx", minimumWidth: 860 },
    { file: "admin-front/src/pages/disputes/index.tsx", minimumWidth: 860 },
    { file: "admin-front/src/pages/aml/cases/index.tsx", minimumWidth: 860 },
    { file: "admin-front/src/pages/aml/rules/index.tsx", minimumWidth: 860 },
    { file: "admin-front/src/pages/aml/screenings/index.tsx", minimumWidth: 860 },
    { file: "admin-front/src/pages/aml/reports/index.tsx", minimumWidth: 860 },
    { file: "admin-front/src/pages/merchants/components/MerchantTransactionDialog.tsx", minimumWidth: 880 },
];

describe("side inspectors are one column", () => {
    it.each(stackedDrawers)("$file stacks its context sections", ({ file, minimumWidth }) => {
        const source = read(file);
        expect(source).not.toMatch(/repeat\(auto-fit,\s*minmax\((240|280)px/);
        const widths = [...source.matchAll(/width=\{(\d{3,4})\}/g)].map((match) => Number(match[1]));
        expect(widths.length).toBeGreaterThan(0);
        expect(Math.max(...widths)).toBeGreaterThanOrEqual(minimumWidth);
    });

    it("the approval drawer is wide, single-column and keeps the technical payload collapsed", () => {
        const source = read("admin-front/src/pages/approvals/index.tsx");
        expect(source).toContain("width={1000}");
        expect(source).not.toMatch(/repeat\(auto-fit,\s*minmax\(240px/);
        expect(source).toContain("<details class=\"pg-approval-technical\">");
        expect(source).toContain("<ApprovalChangeTable");
    });

    it("drawer spacing tokens are applied by the shared overlay styles", () => {
        const css = read("packages/ui/src/tokens/parts/overlays.css");
        expect(css).toContain("var(--pg-space-drawer-header, 16px 20px)");
        expect(css).toContain("var(--pg-space-drawer-body, 20px)");
        expect(css).toContain("var(--pg-space-drawer-footer, 12px 20px)");
    });
});
