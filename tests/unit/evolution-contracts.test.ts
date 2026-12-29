import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (rel: string): string => readFileSync(join(REPO_ROOT, rel), "utf8");
const readJson = <T>(rel: string): T => JSON.parse(read(rel)) as T;

const walkRust = (dir: string): string[] => {
    const out: string[] = [];
    for (const entry of readdirSync(dir)) {
        const path = join(dir, entry);
        if (statSync(path).isDirectory()) out.push(...walkRust(path));
        else if (entry.endsWith(".rs")) out.push(path);
    }
    return out;
};

interface PolicyRoute {
    method: string;
    path: string;
    channel: string;
    authn: string;
    authorities: string[];
    makerChecker: string | null;
}

const ROUTES = readJson<PolicyRoute[]>("backend-rs/bins/core-rs/routes-policy.json");
const ROUTE_BY_KEY = new Map(ROUTES.map((route) => [`${route.method} ${route.path}`, route]));

const route = (method: string, path: string): PolicyRoute => {
    const match = ROUTE_BY_KEY.get(`${method} ${path}`);
    expect(match, `${method} ${path} must be in the core route policy`).toBeDefined();
    return match as PolicyRoute;
};

describe("Evolution v2 core contracts", () => {
    test("the core route policy carries 679 unique routes, including provider policy, introspection, roles, capture, settlement-fetch, refresh, POS cancel, financial integrity and the external merchant API", () => {
        expect(ROUTES).toHaveLength(679);
        expect(route("GET", "/internal/admin/provider-policy").channel).toBe("admin");
        expect(route("POST", "/internal/auth/introspect").channel).toBe("internal");
        const keys = new Set(ROUTES.map((entry) => `${entry.method} ${entry.path}`));
        expect(keys.size).toBe(ROUTES.length);

        // Flow-engine phases (E-F05): capture is payer-facing; settlement-fetch is a staff retry.
        expect(route("POST", "/internal/checkout/pay/:linkKey/logs/:attemptId/capture").channel).toBe("checkout");
        expect(route("POST", "/internal/admin/checkout/pay/:linkKey/logs/:attemptId/settlement-fetch").channel).toBe(
            "admin",
        );

        // Refresh rotation routes exist for both session channels and are unauthenticated by design
        // (the opaque refresh token is the credential).
        for (const channel of ["admin", "merchant"]) {
            const refresh = route("POST", `/internal/${channel}/auth/refresh`);
            expect(refresh.authn).toBe("none");
        }

        // POS cashier cancel + the external (API token) surface.
        expect(route("POST", "/internal/merchant/pos/screens/:screenCode/cancel").authn).toBe("session");
        expect(route("POST", "/internal/merchant/external/payments/:reference/refund").authn).toBe(
            "session_or_api_token",
        );
        expect(route("GET", "/internal/merchant/external/webhooks/endpoints").authn).toBe("session_or_api_token");
        expect(route("POST", "/internal/merchant/external/webhooks/endpoints").authn).toBe("session_or_api_token");
        expect(route("DELETE", "/internal/merchant/external/webhooks/endpoints/:id").authn).toBe(
            "session_or_api_token",
        );
        expect(route("GET", "/internal/merchant/external/reports/catalog").authn).toBe("session_or_api_token");
        expect(route("POST", "/internal/merchant/external/reports/:code/execute").authn).toBe(
            "session_or_api_token",
        );
        expect(
            route(
                "GET",
                "/internal/merchant/external/reports/bundles/:bundleId/assets/:assetKey/signed-url",
            ).authn,
        ).toBe("session_or_api_token");
    });

    test("subject_context resolves the six string-keyed subjects without binding a nil UUID", () => {
        const approvals = read("backend-rs/bins/core-rs/src/routes/admin_operations/approvals.rs");
        const uuidStart = approvals.indexOf("fn uuid_context_sql");
        const contextStart = approvals.indexOf("async fn subject_context");
        expect(uuidStart).toBeGreaterThan(-1);
        expect(contextStart).toBeGreaterThan(uuidStart);
        const uuidBody = approvals.slice(uuidStart, contextStart);
        const contextBody = approvals.slice(contextStart);

        // The string keys must NOT be routed through the UUID helper (`uuid_bind` would bind nil).
        for (const subject of ["WORKER_CONTROL", "FEATURE_FLAG", "PLATFORM_SETTING", "CONFIG_DEFINITION_OVERRIDE", "BACKUP_POLICY"]) {
            expect(uuidBody).not.toContain(`"${subject}" =>`);
            expect(contextBody).toContain(`"${subject}"`);
        }

        // CASHOUT_REQUEST is UUID-keyed but string-addressed by the approval subject id.
        expect(uuidBody).toContain(`"CASHOUT_REQUEST" =>`);

        // Each branch returns the fields the approvals drawer renders (worker name, flag key,
        // setting key/scope, policy payload, cash-out wallet currency).
        expect(contextBody).toContain("FROM worker_controls WHERE name = $1");
        expect(contextBody).toContain("'batchSize',batch_size");
        expect(contextBody).toContain("FROM feature_flags WHERE key = $1");
        expect(contextBody).toContain("setting_context(");
        expect(contextBody).toContain('"contextType": "BACKUP_POLICY"');
        expect(uuidBody).toContain("JOIN wallets w ON w.id = c.wallet_id");
        expect(uuidBody).toContain("'currency',w.currency");

        // The detail route actually calls it.
        expect(approvals).toContain("subject_context(state, &subject_type, &subject_id, &payload)");
    });

    test("PLATFORM_SETTING and BENEFICIAL_OWNER are executable dispatcher subjects", () => {
        const subject = read("backend-rs/crates/pg-domain-gov/src/subject.rs");
        const start = subject.indexOf("pub const fn is_executable_by_dispatcher");
        const end = subject.indexOf("pub const fn is_executed_outside_dispatcher");
        expect(start).toBeGreaterThan(-1);
        expect(end).toBeGreaterThan(start);
        const executable = subject.slice(start, end);

        expect(executable).toContain("| Self::PlatformSetting");
        expect(executable).toContain("| Self::BeneficialOwner");

        const outsideStart = subject.indexOf("pub const fn is_executed_outside_dispatcher");
        const outside = subject.slice(outsideStart, outsideStart + 400);
        expect(outside).toContain("Self::BackupPolicy");
        expect(outside).toContain("Self::ReportAmlBypass");
        expect(outside).not.toContain("Self::PlatformSetting");
        expect(outside).not.toContain("Self::BeneficialOwner");

        // Dispatcher routing agrees with the taxonomy.
        const dispatcher = read("backend-rs/crates/pg-gov-exec/src/common.rs");
        expect(dispatcher).toContain('"BENEFICIAL_OWNER"');
        expect(dispatcher).toContain('"PLATFORM_SETTING"');
        expect(dispatcher).toContain("crate::evolution::execute");
    });

    test("catalog_create is a module and the dispatcher branches on CREATE before the expire/deactivate path", () => {
        const lib = read("backend-rs/crates/pg-gov-exec/src/lib.rs");
        expect(lib).toContain("pub mod catalog_create;");

        const create = read("backend-rs/crates/pg-gov-exec/src/catalog_create.rs");
        expect(create).toContain("pub fn is_create_payload");
        expect(create).toContain("pub async fn create_commission_profile");
        expect(create).toContain("pub async fn create_velocity_rule");
        expect(create).toContain('"action"');
        expect(create).toContain('"kind"');
        expect(create.toUpperCase()).toContain("\"CREATE\"");

        const commerce = read("backend-rs/crates/pg-gov-exec/src/commerce.rs");
        expect(commerce).toContain("crate::catalog_create::is_create_payload");
        expect(commerce).toContain("crate::catalog_create::create_commission_profile");
        expect(commerce).toContain("crate::catalog_create::create_velocity_rule");

        // The create routes propose maker-checker approvals and answer 202 instead of inserting.
        const catalog = read("backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs");
        expect(catalog).toContain('"proposeApproval"');
        expect(catalog).toContain('"kind": "CREATE"');
        expect(catalog).toContain('"COMMISSION_PROFILE"');
        expect(catalog).toContain('"VELOCITY_RULE"');
        expect(catalog).toContain("StatusCode::ACCEPTED");
    });

    test("ConfigDefinition.requires_approval is enforced, with effective windows and duplicate-pending protection", () => {
        const adminEvolution = read("backend-rs/bins/core-rs/src/routes/admin_evolution.rs");
        expect(adminEvolution).toContain("def.requires_approval");
        expect(adminEvolution).toContain("CONFIG_APPROVAL_REQUIRED");
        expect(adminEvolution).toContain("proposeApproval");
        expect(adminEvolution).toContain("CONFIG_EFFECTIVE_WINDOW_INVALID");
        expect(adminEvolution).toContain("pending_approval_id");
        expect(adminEvolution).toContain('"CONFIG_DEFINITION_OVERRIDE"');
        expect(adminEvolution).toContain('"effectiveFrom"');
        expect(adminEvolution).toContain('"effectiveTo"');

        const registry = read("backend-rs/crates/pg-config/src/registry.rs");
        expect(registry).toContain("pub requires_approval: Option<String>");
        expect(registry).toMatch(/requires_approval:\s+Some\("PLATFORM_SETTING"\.to_owned\(\)\)/);

        // The executor applies the approval window, not just "now".
        const evolution = read("backend-rs/crates/pg-gov-exec/src/evolution.rs");
        expect(evolution).toContain("effective_from");
        expect(evolution).toContain("effective_to");
        expect(evolution).toContain("execute_config_override");
    });

    test("worker_controls seed names equal runtime names and legacy slugs only map onto seeded workers", () => {
        const adminEvolution = read("backend-rs/bins/core-rs/src/routes/admin_evolution.rs");
        const defaultsStart = adminEvolution.indexOf("const WORKER_DEFAULTS");
        const defaultsEnd = adminEvolution.indexOf("];", defaultsStart);
        expect(defaultsStart).toBeGreaterThan(-1);
        const defaults = adminEvolution.slice(defaultsStart, defaultsEnd);

        const seededNames = [...defaults.matchAll(/\("([A-Za-z0-9_]+)",\s*\d+/g)].map((match) => match[1]);
        expect(seededNames.length).toBeGreaterThanOrEqual(28);
        for (const name of seededNames) {
            // A kebab/slug row can never match `Worker::name()` at runtime.
            expect(name).not.toContain("-");
            expect(name).toMatch(/^[A-Z]/);
        }
        expect(new Set(seededNames).size).toBe(seededNames.length);

        // Every seeded row name is a real registered worker identity. The worker runtime matches
        // `worker_controls.name` against these exact strings, so a friendly slug is inert.
        const workerSource = [
            ...walkRust(join(REPO_ROOT, "backend-rs/crates/pg-workers/src")),
            join(REPO_ROOT, "backend-rs/bins/core-rs/src/worker_runtime.rs"),
        ]
            .map((file) => readFileSync(file, "utf8"))
            .join("\n");
        for (const name of seededNames) {
            expect(workerSource, `${name} is not a runtime worker name`).toContain(name);
        }

        const aliasStart = adminEvolution.indexOf("const LEGACY_WORKER_CONTROL_NAMES");
        const aliasEnd = adminEvolution.indexOf("];", aliasStart);
        const aliases = [...adminEvolution.slice(aliasStart, aliasEnd).matchAll(/\("([a-z0-9-]+)",\s*"([A-Za-z0-9_]+)"\)/g)];
        expect(aliases.length).toBeGreaterThan(0);
        for (const [, slug, runtimeName] of aliases) {
            expect(slug).toContain("-");
            expect(seededNames).toContain(runtimeName);
        }

        // The runtime honours the same aliases and consumes batch/concurrency/dry-run.
        const runtime = read("backend-rs/crates/pg-workers/src/runtime.rs");
        expect(runtime).toContain("WORKER_CONTROL_ALIASES");
        expect(runtime).toContain("batch_size");
        expect(runtime).toContain("concurrency");
        expect(runtime).toContain("dry_run");
        expect(runtime).toContain("WorkerControlSnapshot");

        // Money-critical approvals also use the runtime names.
        const workerConfig = read("backend-rs/crates/pg-config/src/workers.rs");
        expect(workerConfig).toContain('"OutboxRelayWorker"');
        expect(workerConfig).toContain('"MerchantWebhookWorker"');
        expect(workerConfig).toContain("LEGACY_MONEY_CRITICAL_ALIASES");
        const criticalBlock = workerConfig.slice(
            workerConfig.indexOf("pub const MONEY_CRITICAL_WORKERS"),
            workerConfig.indexOf("pub const LEGACY_MONEY_CRITICAL_ALIASES"),
        );
        for (const name of [...criticalBlock.matchAll(/"([^"]+)"/g)].map((match) => match[1])) {
            expect(name).not.toContain("-");
        }
    });

    test("runtime feature-flag gates use the rules evaluator at checkout/search and the flag row at the token-default site", () => {
        const checkout = read("backend-rs/bins/core-rs/src/routes/checkout.rs");
        expect(checkout).toContain("fn feature_enabled");
        expect(checkout).toContain("pg_config::evaluate_flag");
        expect(checkout).toContain("rules_json");
        expect(checkout).toContain('"sse_ring_buffer_v2"');

        const inbound = read("backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs");
        expect(inbound).toContain('"async_inbound_v2"');
        expect(inbound).toContain("feature_enabled(");

        // Campaign v2 reads the flag once per search request in the route module and hands the
        // evaluated boolean to the providers (`set_arabic_fts_enabled`), instead of calling the
        // evaluator from every provider.
        const search = read("backend-rs/bins/core-rs/src/routes/search.rs");
        expect(search).toContain('feature_flag_enabled(');
        expect(search).toContain('"arabic_fts_search"');
        const providers = read("backend-rs/bins/core-rs/src/routes/search/providers.rs");
        expect(providers).toContain("set_arabic_fts_enabled");

        // `feature_flag_enabled` is the shared evaluator (not a bare enabled-column read).
        const adminEvolution = read("backend-rs/bins/core-rs/src/routes/admin_evolution.rs");
        const helperStart = adminEvolution.indexOf("pub async fn feature_flag_enabled");
        const helper = adminEvolution.slice(helperStart, helperStart + 1_600);
        expect(helper).toContain("evaluate_flag(");

        // The v2-token default is a flag gate (the account route reads the enabled row).
        const accountWrites = read("backend-rs/bins/core-rs/src/routes/merchant/account_writes.rs");
        expect(accountWrites).toContain("api_tokens_v2_default");
        expect(accountWrites).toContain("feature_flags");
    });

    test("approval advisory canCheck derives from the same domain roles the dispatcher enforces", () => {
        const approvals = read("backend-rs/bins/core-rs/src/routes/admin_operations/approvals.rs");
        const start = approvals.indexOf("fn check_blocked_reason");
        const end = approvals.indexOf("pub(super) async fn detail");
        const body = approvals.slice(start, end);
        expect(body).toContain("ApprovalSubjectType::from_wire");
        expect(body).toContain("domain_checker_roles()");
        expect(body).toContain("_CHECKER_DOMAIN_FORBIDDEN");
    });
});
