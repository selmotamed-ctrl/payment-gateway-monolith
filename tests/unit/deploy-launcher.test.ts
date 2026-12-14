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

  test("skips the pgctl rebuild when the binary is newer than every control-plane source", () => {
    expect(script).toContain('CANDIDATE="${REPO_ROOT}/backend-rs/target/release/pgctl"');
    expect(script).toContain('find "${watch}" -newer "${CANDIDATE}"');
    for (const path of [
      "backend-rs/bins/pgctl",
      "backend-rs/crates/pg-deploy-config",
      "backend-rs/crates/pg-deploy-plan",
      "backend-rs/Cargo.toml",
      "backend-rs/Cargo.lock",
      "backend-rs/rust-toolchain.toml",
    ]) {
      expect(script).toContain(path);
    }
  });

  test("supports forcing a pgctl rebuild and skipping the bootstrap explicitly", () => {
    expect(script).toContain('PGCTL_REBUILD_CLI:-0');
    expect(script).toContain('PGCTL_SKIP_BOOTSTRAP:-0');
  });

  test("agent governance rules enforce ask-never-bypass and production AUTO_GENERATE_MISSING_SECRETS ban", () => {
    const agents = readFileSync(join(REPO_ROOT, "AGENTS.md"), "utf8");
    const quickMode = readFileSync(join(REPO_ROOT, ".opencode", "quick-mode.md"), "utf8");
    const quickAgent = readFileSync(join(REPO_ROOT, ".opencode", "agents", "quick.md"), "utf8");

    expect(agents).toContain("Deployment Safety & Missing-Input Policy");
    expect(agents).toContain("AUTO_GENERATE_MISSING_SECRETS=true` is hard-forbidden in `production`");
    expect(agents).toContain("--skip-state-backup");
    expect(quickMode).toContain("STOP and ask the user");
    expect(quickAgent).toContain("STOP and ask the user");
  });
});
