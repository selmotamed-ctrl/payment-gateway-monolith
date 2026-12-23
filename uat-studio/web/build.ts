import { copyFileSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { resolve } from "node:path";

const rootDir = resolve(import.meta.dir, "..");
const outDir = resolve(rootDir, "dist");
const fast = process.argv.includes("--fast");

mkdirSync(outDir, { recursive: true });
rmSync(resolve(outDir, "app.js.map"), { force: true });

const result = await Bun.build({
  entrypoints: [resolve(rootDir, "web/src/main.ts")],
  outdir: outDir,
  naming: "app.[ext]",
  target: "browser",
  minify: !fast,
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

if (!existsSync(resolve(outDir, "index.html"))) {
  console.error("UAT Studio web build failed: dist/index.html is missing");
  process.exit(1);
}
if (!existsSync(resolve(outDir, "app.js")) || !existsSync(resolve(outDir, "app.css"))) {
  console.error("UAT Studio web build failed: dist/app.js or dist/app.css is missing");
  process.exit(1);
}

console.log(
  `[uat-studio/web] Built ${result.outputs.length} bundle artifact(s) + index.html + app.css -> ${outDir}`,
);
