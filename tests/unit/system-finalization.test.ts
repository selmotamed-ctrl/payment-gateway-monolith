import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (rel: string): string => readFileSync(join(REPO_ROOT, rel), "utf8");

describe("system finalization F1-F5 regression contracts", () => {
  test("F2 governance subjects and evolution execution handlers are wired", () => {
    const subjectRs = read("backend-rs/crates/pg-domain-gov/src/subject.rs");
    expect(subjectRs).toContain("WorkerControl");
    expect(subjectRs).toContain("FeatureFlag");
    expect(subjectRs).toContain("ConfigDefinitionOverride");
    expect(subjectRs).toContain("CashoutRequest");
    expect(subjectRs).toContain("is_executable_by_dispatcher");

    const evolutionExec = read("backend-rs/crates/pg-gov-exec/src/evolution.rs");
    expect(evolutionExec).toContain("execute_cashout_request");
    expect(evolutionExec).toContain("CASHOUT_SUBTRACTION");
    expect(evolutionExec).toContain("LedgerScenario::Cashout");
  });

  test("F2/F3 workers implement daily balances, delivery attempts, grace expiry, and AML monitoring", () => {
    const expiryRs = read("backend-rs/crates/pg-workers/src/expiry.rs");
    // Campaign v2 made grace_expires_at a durable, indexed claim column; the sweeper now filters
    // on it directly instead of COALESCE(grace_expires_at, expires_at).
    expect(expiryRs).toContain("grace_expires_at <= $1");

    const joinExpiryRs = read(
      "backend-rs/crates/pg-workers/src/remaining_workers/join_request_expiry.rs",
    );
    expect(joinExpiryRs).toContain("INFO_REQUESTED");
    expect(joinExpiryRs).toContain("sla_paused_at IS NULL");

    const webhookRs = read(
      "backend-rs/crates/pg-workers/src/lifecycle_workers/merchant_webhook.rs",
    );
    expect(webhookRs).toContain("webhook_delivery_attempts");

    const amlWorkerRs = read(
      "backend-rs/crates/pg-workers/src/compliance_workers/aml_monitoring.rs",
    );
    expect(amlWorkerRs).toContain("AmlMonitoringWorker");
  });

  test("F3 migrations and admin wire-logs / correctedFromReportId contracts are present", () => {
    const wireMigration = read(
      "backend-rs/db/migrations/20261202100000_gateway_wire_logs/migration.sql",
    );
    expect(wireMigration).toContain(`CREATE TABLE IF NOT EXISTS "gateway_wire_logs"`);
    expect(wireMigration).toContain("corrected_from_report_id");

    const adminEdgeRoutes = read("backend-rs/bins/admin-edge/src/routes.rs");
    expect(adminEdgeRoutes).toContain(`"/gateways/:id/wire-logs"`);

    const amlView = read("backend-rs/bins/core-rs/src/routes/admin_aml/view.rs");
    expect(amlView).toContain(`"correctedFromReportId": report.corrected_from_report_id`);
  });

  test("F4 deploy config defaults to Rust, passes KMS_MASTER_KEY credential, and pins CI Bun version", () => {
    const deployModel = read("backend-rs/crates/pg-deploy-config/src/model.rs");
    expect(deployModel).not.toContain("implementation: ImplKind::Ts");

    const systemdRs = read("backend-rs/crates/pg-deploy-plan/src/systemd.rs");
    expect(systemdRs).toContain(`push("KMS_MASTER_KEY", "kms_master_key")`);

    const renderRs = read("backend-rs/crates/pg-deploy-plan/src/storage/render.rs");
    expect(renderRs).toContain("NOBYPASSRLS");
    expect(renderRs).toContain("pgw_core_rt");
    expect(renderRs).toContain("pgw_merchant_rt");

    const releaseYml = read(".github/workflows/release.yml");
    expect(releaseYml).toMatch(/BUN_VERSION:\s*"[0-9]+\.[0-9]+\.[0-9]+"/);
  });

  test("F5 generated Guide & Academy use finalized Rust/ntex architecture without resolved-gap contradictions", () => {
    const guideArticles = read("admin-front/src/content/guide/generated/articles.en.json");
    expect(guideArticles).toContain("core-rs");
    expect(guideArticles).not.toContain(
      "There is no resend cap, and no working resend path, in the current code.",
    );
    expect(guideArticles).not.toContain(
      "The current code has no second Finance approval step and never writes `SUBTRACTED`.",
    );
    expect(guideArticles).not.toContain(
      "The sg-place-legal-hold card exists, but the current dialog does not call useSafeguard",
    );

    const lessons = read("admin-front/src/content/academy/generated/lessons.en.json");
    expect(lessons).toContain("core-rs");
    expect(lessons).not.toContain(
      "The current code does **not** create a suspicious-activity report draft automatically",
    );
  });
});
