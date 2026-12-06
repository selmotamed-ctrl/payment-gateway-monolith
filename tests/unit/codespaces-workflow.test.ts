import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const workflow = readFileSync(join(REPO_ROOT, ".github/workflows/ci.yml"), "utf8");
const launcher = readFileSync(join(REPO_ROOT, "scripts/codespaces-start.sh"), "utf8");

/** The `codespaces` job: its header until the next top-level job key. */
const codespacesJob = (): string => {
  const lines = workflow.split("\n");
  const start = lines.indexOf("  codespaces:");
  expect(start).toBeGreaterThanOrEqual(0);
  let end = lines.length;
  for (let index = start + 1; index < lines.length; index += 1) {
    // A job key is indented exactly two spaces (`name:` or `name (matrix):`).
    if (/^ {2}[A-Za-z0-9_-]+(?: \([^)]*\))?:$/.test(lines[index]!)) {
      end = index;
      break;
    }
  }
  return lines.slice(start, end).join("\n");
};

describe("codespaces CI job", () => {
  test("boots the core profile detached instead of supervising the runner", () => {
    const job = codespacesJob();
    expect(job).toContain("./scripts/codespaces-start.sh start core --detach");
    // A bare `start core` blocks on `pgctl local up` until the job timeout.
    expect(job).not.toMatch(/codespaces-start\.sh start core\s*$/m);
  });

  test("proves mTLS in both directions before checking idempotence", () => {
    const job = codespacesJob();
    expect(job).toContain("core-rs enforces mTLS");
    expect(job).toMatch(
      /if curl -ksf --max-time 5 https:\/\/127\.0\.0\.1:4000\/health >\/dev\/null; then/,
    );
    expect(job).toContain("--cert .local/certs/admin-back-client.crt");
    expect(job).toContain("--key .local/certs/admin-back-client.key");
    expect(job).toContain("rejected without a certificate; accepted with the dev client certificate");
  });

  test("checks that the second start reuses the seed and keeps core healthy", () => {
    const job = codespacesJob();
    expect(job).toContain("before=\"$(stat -c %Y .local/codespaces/seed.done)\"");
    expect(job).toContain("after=\"$(stat -c %Y .local/codespaces/seed.done)\"");
    expect(job).toContain('test "$before" = "$after"');
  });

  test("stops the supervised stack and keeps diagnostic logs when a step fails", () => {
    const job = codespacesJob();
    expect(job).toMatch(/name: Stop\n\s+if: always\(\)\n\s+run: \.\/scripts\/codespaces-start\.sh stop/);
    expect(job).toContain("if: failure() || cancelled()");
    expect(job).toContain(".local/codespaces/logs/*.log");
  });
});

describe("codespaces launcher detachment", () => {
  test("accepts --detach and documents it", () => {
    expect(launcher).toContain("--detach) detach=1");
    expect(launcher).toContain("start core --detach");
    expect(launcher).toContain("start_supervisor_detached");
  });

  test("backgrounds `pgctl local up`, records its pid and waits for core health", () => {
    expect(launcher).toContain('nohup env PGCTL_SECRETS_FILE="$SECRETS_FILE"');
    expect(launcher).toContain("local up --profile \"$profile\" --config \"$PGCTL_TOML\"");
    expect(launcher).toContain("wait_for_core_health");
    expect(launcher).toContain('https://127.0.0.1:$CORE_PORT/health');
    expect(launcher).toContain("admin-back-client.crt");
  });

  test("stop terminates the supervisor before the recorded services and never blocks", () => {
    const stop = /cmd_stop\(\) \{\n([\s\S]*?)\n\}/.exec(launcher)?.[1] ?? "";
    expect(stop).toContain("stop_supervisor");
    expect(stop.indexOf("stop_supervisor")).toBeLessThan(stop.indexOf("local down"));
    expect(launcher).toMatch(/stop_supervisor\(\) \{[\s\S]*kill -TERM "\$pid"[\s\S]*kill -KILL "\$pid"/);
  });

  test("keeps the credential-set KMS key consistent between seeds and runtime", () => {
    const example = readFileSync(join(REPO_ROOT, "backend-rs/pgctl.dev.toml.example"), "utf8");
    expect(example).toMatch(/^kms_keys_json = "secret:KMS_KEYS_JSON"$/m);
    expect(launcher).toContain('kms_keys_json = "secret:KMS_KEYS_JSON"');
  });
});
