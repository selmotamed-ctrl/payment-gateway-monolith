import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const ci = readFileSync(join(REPO_ROOT, ".github/workflows/ci.yml"), "utf8");

const job = (name: string): string => {
  const lines = ci.split("\n");
  const start = lines.indexOf(`  ${name}:`);
  expect(start).toBeGreaterThanOrEqual(0);
  let end = lines.length;
  for (let index = start + 1; index < lines.length; index += 1) {
    if (/^ {2}[A-Za-z0-9_-]+(?: \([^)]*\))?:$/.test(lines[index]!)) {
      end = index;
      break;
    }
  }
  return lines.slice(start, end).join("\n");
};

describe("CI content, provider-contract and browser gates", () => {
  test("design job checks provider contract drift and Guide/Academy clarity", () => {
    const design = job("design");
    expect(design).toContain("bun scripts/provider-contracts/build.ts --check");
    expect(design).toContain("bun scripts/overhaul-guide-and-academy-clarity.ts --check");
  });

  test("fresh workflow also validates provider contracts and Guide/Academy references before deploying", () => {
    const fresh = readFileSync(join(REPO_ROOT, ".github/workflows/fresh.yml"), "utf8");
    expect(fresh).toContain("Verify provider contracts and Guide/Academy references");
    expect(fresh).toContain("bun scripts/provider-contracts/build.ts --check");
    expect(fresh).toContain("bun scripts/overhaul-guide-and-academy-clarity.ts --check");
    const compose = readFileSync(join(REPO_ROOT, ".devcontainer/docker-compose.yml"), "utf8");
    expect(compose).toContain("FAKE_RAILS_DB_NAME: payment_gateway_fake_rails");
    expect(compose).toContain("FAKE_RAILS_DB_USER: gw_fake_rails");
  });

  test("content job verifies extractor snapshots and Companion", () => {
    const content = job("content");
    expect(content).toContain("bun install --frozen-lockfile");
    expect(content).toContain("bun run content:guide && bun run content:academy");
    expect(content).toContain("git diff --exit-code");
    expect(content).toContain("admin-front/src/content/guide/generated");
    expect(content).toContain("admin-front/src/content/academy/generated");
    expect(content).toContain("backend-rs/content/academy/catalog.json");
    expect(content).toContain("backend-rs/content/academy/exam-bank.json");
    expect(content).toContain("bun run content:check");
    expect(content).toContain("bun run typecheck");
    expect(content).toContain("bun test");
    expect(content).toContain("bun run build");
  });

  test("fake-rails-front unit tests run in the unit-tests matrix", () => {
    const unit = job("unit-tests");
    expect(unit).toContain("- fake-rails-front");
    expect(unit).toContain("bun run test:unit");
  });

  test("playwright job builds previews, installs Chromium and runs mocked portal + Fake Rails suites", () => {
    const playwright = job("playwright");
    expect(playwright).toContain("bun-version: \"1.4.5\"");
    expect(playwright).toContain("for workspace in packages/ui admin-front merchant-front checkout-front fake-rails-front tests");
    expect(playwright).toContain("bunx playwright install --with-deps chromium");
    expect(playwright).toContain("bunx playwright test --project=admin --project=merchant --project=checkout");
    expect(playwright).toContain("bunx playwright test -c playwright.exhaustive.config.ts --project=fake-rails");
  });
});
