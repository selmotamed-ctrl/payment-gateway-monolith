import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const script = readFileSync(join(REPO_ROOT, "deploy", "deploy.sh"), "utf8");

describe("deploy launcher", () => {
  test("checks the resolved env-file mode, including symlinks", () => {
    expect(script).toContain("stat -Lc '%a'");
    expect(script).toContain("stat -L -f '%Lp'");
    expect(script).not.toContain("MODE=\"$(stat -c '%a'");
  });

  test("bootstraps pgctl with the workspace lockfile", () => {
    expect(script).toContain("cargo build --quiet --release --locked -p pgctl");
  });
});
