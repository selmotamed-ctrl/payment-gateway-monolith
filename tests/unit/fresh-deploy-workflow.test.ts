import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const workflow = readFileSync(join(REPO_ROOT, ".github/workflows/fresh.yml"), "utf8");

describe("fresh deploy workflow", () => {
  test("is manual-only, read-only and non-overlapping", () => {
    expect(workflow).toContain("name: Fresh deploy");
    expect(workflow).toMatch(/^on:\n  workflow_dispatch:/m);
    expect(workflow).not.toMatch(/^  (push|pull_request):/m);
    expect(workflow).toContain("group: fresh-deploy");
    expect(workflow).toContain("cancel-in-progress: false");
    expect(workflow).toContain("permissions:\n  contents: read");
  });

  test("materialises the deployment env and SSH key from the documented secrets", () => {
    expect(workflow).toContain("${{ secrets.DEPLOY_ENV }}");
    expect(workflow).toContain("${{ secrets.SSH_KEY }}");
    expect(workflow).toContain("deploy/deploy.env");
    expect(workflow).toContain("~/.ssh/deploy_key");
    expect(workflow).toContain("chmod 600");
    expect(workflow).toContain("ssh-keygen -y -f");
  });

  test("runs the destructive fresh deploy with non-interactive flags", () => {
    expect(workflow).toContain('./deploy/deploy.sh deploy/deploy.env "${FLAGS[@]}"');
    expect(workflow).toContain(
      "FLAGS=(--fresh --force-fresh --accept-new-host-keys --yes --skip-build)",
    );
    expect(workflow).toContain("--skip-preflight");
    expect(workflow).toContain("--skip-watch");
  });

  test("parallelises the builds and reuses them in the deploy", () => {
    expect(workflow).toContain("Build release binaries, portals and UAT in parallel");
    expect(workflow).toContain("portal_build_parallel");
    expect(workflow).toContain("xargs -P");
    expect(workflow).toContain('PGCTL_SKIP_BOOTSTRAP: "1"');
    expect(workflow).toContain("--skip-build");
    expect(workflow).toContain("runner:");
    expect(workflow).toContain("runs-on: ${{ inputs.runner }}");
  });

  test("installs the toolchain and frontend lockfiles the deploy builds need", () => {
    expect(workflow).toContain('toolchain: "1.100.1"');
    expect(workflow).toContain("oven-sh/setup-bun@v2");
    expect(workflow).toContain(
      "packages/ui admin-front merchant-front checkout-front fake-rails-front uat-studio",
    );
    expect(workflow).toContain("bun install --frozen-lockfile");
  });

  test("keeps the runner inside the stage-7 firewall allowlist", () => {
    expect(workflow).toContain("Allow this runner through the target firewall");
    expect(workflow).toContain("LAN_ALLOWLIST_INPUT");
    expect(workflow).toContain("https://api.ipify.org");
    expect(workflow).toContain("LAN_ALLOWED_CIDRS");
  });

  test("supports verbose streaming", () => {
    expect(workflow).toContain("verbose:");
    expect(workflow).toContain("FLAGS+=(--verbose)");
  });
});
