import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(import.meta.dirname, "../..");
const read = (path: string) => readFileSync(resolve(root, path), "utf8");

describe("merchant landing performance guards", () => {
    it("keeps the shared XLSX library out of the initial uiConfig chunk", () => {
        for (const portal of ["merchant-front", "admin-front"]) {
            const source = read(`${portal}/src/uiConfig.tsx`);
            expect(source, portal).toContain('await import("@/utils/xlsx")');
            expect(source, portal).not.toContain('import { xlsxUIPipeline } from "@/utils/xlsx"');
        }
    });

    it("keeps portal-only dialogs out of the public app shell", () => {
        const app = read("merchant-front/src/App.tsx");
        const layout = read("merchant-front/src/layouts/default.tsx");
        expect(app).not.toContain("PgConfirmDialog");
        expect(app).not.toContain("PgDetailsDialog");
        expect(layout).toContain("PgConfirmDialog");
        expect(layout).toContain("PgDetailsDialog");
    });

    it("does not reintroduce full-viewport blur or backdrop filters on the landing page", () => {
        const css = [
            "landing.base.css",
            "landing.hero.css",
            "landing.sections.css",
            "landing.motion.css",
        ]
            .map((file) => read(`merchant-front/src/pages/public/landing/${file}`))
            .join("\n");
        expect(css).not.toContain("filter: blur(76px)");
        expect(css).not.toContain("filter: blur(50px)");
        expect(css).not.toContain("filter: blur(30px)");
        expect(css).not.toContain("filter: blur(46px)");
        expect(css).not.toContain("filter: blur(26px)");
        expect(css).not.toContain("backdrop-filter:");
    });

    it("renders gzip for portal assets in the Nginx deploy plan", () => {
        const source = read("backend-rs/crates/pg-deploy-plan/src/nginx.rs");
        expect(source).toContain("fn write_gzip_directives");
        expect(source).toContain("gzip_types application/javascript");
        expect(source).not.toContain("text/event-stream;");
    });
});
