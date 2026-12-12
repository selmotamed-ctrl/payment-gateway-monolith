import { mkdirSync, copyFileSync } from "node:fs";
import { resolve } from "node:path";

const rootDir = resolve(import.meta.dir, "..");
const outDir = resolve(rootDir, "dist");

mkdirSync(outDir, { recursive: true });

const result = await Bun.build({
  entrypoints: [resolve(rootDir, "web/src/main.ts")],
  outdir: outDir,
  naming: "app.[ext]",
  target: "browser",
  minify: false,
  sourcemap: "linked",
});

if (!result.success) {
  console.error("UAT Studio web build failed:");
  for (const log of result.logs) {
    console.error(log);
  }
  process.exit(1);
}

copyFileSync(resolve(rootDir, "web/index.html"), resolve(outDir, "index.html"));
copyFileSync(resolve(rootDir, "web/src/styles.css"), resolve(outDir, "app.css"));

console.log(
  `[uat-studio/web] Built ${result.outputs.length} bundle artifact(s) + index.html + app.css -> ${outDir}`,
);
