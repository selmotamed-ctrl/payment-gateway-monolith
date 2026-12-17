import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (relative: string): string => readFileSync(join(REPO_ROOT, relative), "utf8");

describe("Sandbox provider seed wiring", () => {
  const orchestrate = read("backend-rs/bins/pgctl/src/orchestrate.rs");
  const codespaces = read("scripts/codespaces-start.sh");
  const localhost = read("scripts/deploy-localhost.sh");

  test("pgctl up seeds emulated providers on the Sandbox database, never Live", () => {
    expect(orchestrate).toContain("{bin} seed sandbox-providers");
    expect(orchestrate).toContain("sandbox_commands");
    // The old Live bootstrap command must be gone; only the Sandbox stage may seed providers.
    expect(orchestrate).not.toMatch(/seed fake-rails/);
    expect(orchestrate).not.toMatch(/bootstrap\.push\(\(\s*"seed (?:sandbox-providers|fake-rails)"/);
  });

  test("codespaces launcher creates/migrates Sandbox and seeds providers there", () => {
    expect(codespaces).toContain("seed sandbox-providers");
    expect(codespaces).toContain('DATABASE_URL="$SANDBOX_DATABASE_URL"');
    expect(codespaces).toContain("EXECUTION_PLANE=SANDBOX");
    expect(codespaces).not.toMatch(/seed fake-rails/);
  });

  test("local launcher creates/migrates Sandbox, seeds providers there and keeps the Live seed clean", () => {
    expect(localhost).toContain("SANDBOX_DB_NAME");
    expect(localhost).toContain("SANDBOX_MIGRATE_URL");
    expect(localhost).toContain("seed sandbox-providers");
    expect(localhost).toContain('EXECUTION_PLANE=SANDBOX');
    expect(localhost).not.toMatch(/seed fake-rails/);
    expect(localhost).toMatch(/DATABASE_URL="\$SANDBOX_MIGRATE_URL" "\$CORE_BIN" migrate deploy/);
  });
});
