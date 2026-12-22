import { execFileSync } from "node:child_process";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const SCRIPT = join(REPO_ROOT, "scripts", "adaptive-cargo-env.sh");

const runScript = (
  memKb: number,
  cpus: number,
  extraEnv: Record<string, string> = {},
): string =>
  execFileSync("bash", [SCRIPT], {
    encoding: "utf8",
    env: {
      PATH: process.env.PATH ?? "/usr/local/bin:/usr/bin:/bin",
      PGCTL_MEM_AVAILABLE_KB: String(memKb),
      PGCTL_CPU_COUNT: String(cpus),
      ...extraEnv,
    },
  });

describe("adaptive cargo environment", () => {
  test("a 16 GiB host still serialises the two build groups", () => {
    const output = runScript(16 * 1024 * 1024, 8);
    expect(output).toContain("export CARGO_BUILD_JOBS=8");
    expect(output).not.toContain("CARGO_PROFILE_RELEASE_LTO");
    expect(output).toContain("export PGCTL_PORTAL_BUILD_PARALLEL=5");
    expect(output).toContain("export PGCTL_BUILD_CONCURRENT=0");
  });

  test("a very large host can overlap both build budgets", () => {
    const output = runScript(64 * 1024 * 1024, 16);
    expect(output).toContain("export PGCTL_BUILD_CONCURRENT=1");
  });

  test("a 7 GiB CI/WSL host degrades LTO and serialises the build groups", () => {
    const output = runScript(7 * 1024 * 1024, 4);
    expect(output).toContain("export CARGO_BUILD_JOBS=4");
    expect(output).toContain("export CARGO_PROFILE_RELEASE_LTO=thin");
    expect(output).toContain("export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16");
    expect(output).toContain("export CARGO_PROFILE_RELEASE_DEBUG=0");
    expect(output).toContain("export PGCTL_PORTAL_BUILD_PARALLEL=2");
    expect(output).toContain("export PGCTL_BUILD_CONCURRENT=0");
  });

  test("a 14 GiB local box uses thin LTO and scales rustc jobs by its CPU budget", () => {
    const output = runScript(14 * 1024 * 1024, 12);
    expect(output).toContain("export CARGO_BUILD_JOBS=9");
    expect(output).toContain("export CARGO_PROFILE_RELEASE_LTO=thin");
    expect(output).toContain("export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16");
    expect(output).toContain("export CARGO_PROFILE_RELEASE_DEBUG=0");
  });

  test("a 3 GiB host runs one rustc job and one portal build", () => {
    const output = runScript(3 * 1024 * 1024, 8);
    expect(output).toContain("export CARGO_BUILD_JOBS=1");
    expect(output).toContain("export PGCTL_PORTAL_BUILD_PARALLEL=1");
    expect(output).toContain("export PGCTL_BUILD_CONCURRENT=0");
  });

  test("explicit operator settings win", () => {
    const output = runScript(7 * 1024 * 1024, 4, {
      CARGO_BUILD_JOBS: "9",
      CARGO_PROFILE_RELEASE_LTO: "fat",
    });
    expect(output).not.toContain("export CARGO_BUILD_JOBS=");
    expect(output).not.toContain("export CARGO_PROFILE_RELEASE_LTO=");
  });

  test("the fast-deploy profile sizes jobs at ~1 GiB and skips release overrides", () => {
    const output = runScript(4 * 1024 * 1024, 8, {
      PGCTL_BUILD_PROFILE: "fast-deploy",
    });
    expect(output).toContain("export CARGO_BUILD_JOBS=4");
    expect(output).not.toContain("CARGO_PROFILE_RELEASE_LTO");
    expect(output).not.toContain("CARGO_PROFILE_RELEASE_CODEGEN_UNITS");
    expect(output).toContain("export PGCTL_BUILD_CONCURRENT=0");
  });
});
