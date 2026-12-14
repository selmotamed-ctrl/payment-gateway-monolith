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
      'FLAGS=(--fresh --force-fresh --yes --skip-build --known-hosts "${PWD}/deploy/.pgctl-state/known_hosts")',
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
    expect(workflow).toContain("Verify this runner is allowed through the target firewall");
    expect(workflow).toContain("SSH_ALLOWLIST_INPUT");
    expect(workflow).toContain("SSH_ALLOWED_CIDRS");
    expect(workflow).toContain("https://api.ipify.org");
    expect(workflow).toContain("LAN_ALLOWED_CIDRS");
    expect(workflow).toContain("will not widen the durable allowlist");
  });

  test("supports verbose streaming", () => {
    expect(workflow).toContain("verbose:");
    expect(workflow).toContain("FLAGS+=(--verbose)");
  });

  test("restores the long-lived internal PKI and requires explicit rotation", () => {
    expect(workflow).toContain("DEPLOY_PKI_TAR");
    expect(workflow).toContain("Restore internal PKI");
    expect(workflow).toContain("base64 -d | tar -xzf - -C deploy/pki");
    expect(workflow).toContain("TLS_PKI_DIR=deploy/pki");
    expect(workflow).toContain("s|^TLS_PKI_DIR=.*|TLS_PKI_DIR=deploy/pki|");
    expect(workflow).toContain("rotate_certs:");
    expect(workflow).toContain('FLAGS+=(--rotate-certs)');
    expect(workflow).toContain("target already has a different internal CA");
  });

  test("forces the runner key and durable secrets on every role", () => {
    expect(workflow).toContain("_SSH_KEY_PATH");
    expect(workflow).toContain("key = f\"{os.environ['HOME']}/.ssh/deploy_key\"");
    expect(workflow).toContain("AUTO_GENERATE_MISSING_SECRETS=false");
  });

  test("uses pinned SSH host keys when provided and only falls back to TOFU", () => {
    expect(workflow).toContain("DEPLOY_KNOWN_HOSTS");
    expect(workflow).toContain("Restore SSH known hosts");
    expect(workflow).toContain("deploy/.pgctl-state/known_hosts");
    expect(workflow).toContain('FLAGS+=(--accept-new-host-keys)');
    expect(workflow).toContain("No pinned SSH host keys");
  });

  test("does not widen or corrupt the allowlist silently", () => {
    expect(workflow).toContain("from_input=1");
    expect(workflow).toContain("may only contain comma-separated IPv4/IPv6 CIDRs");
    expect(workflow).toContain("allowlist override");
    expect(workflow).toContain("SSH_ALLOWED_CIDRS");
    expect(workflow).toContain("ssh_allowlist:");
    expect(workflow).not.toContain('rm -rf "${HOME}/.local/state/pgctl"');
    expect(workflow).not.toContain('rm -f "${HOME}/.config/pgctl/known_hosts"');
    expect(workflow).toContain("rm -rf deploy/.pgctl-state deploy/pki");
  });

  test("supports restoring control-host state from Google Drive", () => {
    expect(workflow).toContain("restore_state_from_gdrive:");
    expect(workflow).toContain("DEPLOY_STATE_BACKUP_PASSPHRASE");
    expect(workflow).toContain("state restore --env deploy/deploy.env --from-gdrive --latest");
  });
});
