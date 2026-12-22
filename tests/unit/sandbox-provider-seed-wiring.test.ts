import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (relative: string): string => readFileSync(join(REPO_ROOT, relative), "utf8");

describe("Sandbox provider seed wiring", () => {
  const orchestrate = read("backend-rs/bins/pgctl/src/orchestrate.rs");
  const codespaces = read("scripts/codespaces-start.sh");
  const localhost = read("scripts/deploy-localhost.sh");

  test("pgctl up seeds emulated providers on Sandbox, and on Live only behind the explicit attested testing-server opt-in", () => {
    expect(orchestrate).toContain("sandbox-providers");
    expect(orchestrate).toContain("testing-live-providers");
    expect(orchestrate).toContain("seed {command}");
    expect(orchestrate).toContain("sandbox_commands");
    expect(orchestrate).toContain("loaded.config.seed.testing_live_emulators");
    expect(orchestrate).toContain("TESTING_LIVE_EMULATOR_PRODUCTION_FORBIDDEN");
    expect(orchestrate).toContain("TESTING_LIVE_EMULATOR_REQUIRES_TESTING_SERVER");
    // The legacy Live bootstrap command must stay gone.
    expect(orchestrate).not.toMatch(/seed fake-rails/);
    expect(orchestrate).not.toMatch(/bootstrap\.push\(\(\s*"seed (?:sandbox-providers|fake-rails)"/);
  });

  test("codespaces launcher creates/migrates Sandbox, provisions the Fake Rails PostgreSQL store and seeds providers there", () => {
    expect(codespaces).toContain("seed sandbox-providers");
    expect(codespaces).toContain('DATABASE_URL="$SANDBOX_DATABASE_URL"');
    expect(codespaces).toContain("EXECUTION_PLANE=SANDBOX");
    expect(codespaces).not.toMatch(/seed fake-rails/);
    expect(codespaces).toContain('FAKE_RAILS_DB_NAME="${FAKE_RAILS_DB_NAME:-payment_gateway_fake_rails}"');
    expect(codespaces).toContain("CREATE ROLE");
    expect(codespaces).toContain("$FAKE_RAILS_DB_USER");
    expect(codespaces).toContain("FAKE_RAILS_STORE=postgres");
    expect(codespaces).toContain("FAKE_RAILS_DATABASE_URL");
    expect(codespaces).toContain("FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true");
    expect(codespaces).toContain("FAKE_RAILS_PROVIDER_API_KEY");
    expect(codespaces).toContain("FAKE_RAILS_PROVIDER_API_SECRET");
    expect(codespaces).toContain('"$FAKE_RAILS_BIN" db migrate');
    expect(codespaces).toContain("temporary Fake Rails");
    expect(codespaces).toContain('FAKE_RAILS_CONTROL_URL="http://127.0.0.1:$FAKE_RAILS_BACK_PORT"');
    expect(codespaces).toContain('FAKE_RAILS_CONTROL_TOKEN="$FAKE_RAILS_CONTROL_TOKEN"');
    expect(codespaces).toContain("cleanup_seed_fake_rails");
  });

  test("local launcher creates/migrates Sandbox and the Fake Rails PostgreSQL store, seeds providers there and keeps the Live seed clean", () => {
    expect(localhost).toContain("SANDBOX_DB_NAME");
    expect(localhost).toContain("SANDBOX_MIGRATE_URL");
    expect(localhost).toContain("seed sandbox-providers");
    expect(localhost).toContain('EXECUTION_PLANE=SANDBOX');
    expect(localhost).not.toMatch(/seed fake-rails/);
    expect(localhost).toMatch(/DATABASE_URL="\$SANDBOX_MIGRATE_URL" "\$CORE_BIN" migrate deploy/);
    expect(localhost).toContain('FAKE_RAILS_DB_NAME="${FAKE_RAILS_DB_NAME:-payment_gateway_fake_rails}"');
    expect(localhost).toContain("CREATE ROLE");
    expect(localhost).toContain("$FAKE_RAILS_DB_USER");
    expect(localhost).toContain("FAKE_RAILS_STORE=postgres");
    expect(localhost).toContain("FAKE_RAILS_DATABASE_URL");
    expect(localhost).toContain("FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true");
    expect(localhost).toContain("FAKE_RAILS_PROVIDER_API_KEY");
    expect(localhost).toContain('"$BIN_DIR/fake-rails-rs" db migrate');
    expect(localhost).toContain("temporary Fake Rails");
    expect(localhost).toContain('FAKE_RAILS_CONTROL_TOKEN="$FAKE_RAILS_CONTROL_TOKEN"');
    expect(localhost).toContain("cleanup_seed_fake_rails");
  });
});
