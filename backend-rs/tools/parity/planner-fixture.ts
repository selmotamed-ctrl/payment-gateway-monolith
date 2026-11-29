/**
 * Dump the TypeScript planner output (`planHosts`) as a committed fixture for the Rust parity
 * test (D0-T03).
 *
 * Usage:
 *   bun backend-rs/tools/parity/planner-fixture.ts <deploy.env> <out.json>
 *
 * The projection is deliberately narrow: it keeps what the Rust planner must reproduce (service
 * names, ports, SSH placement, database identity and backup identity) and drops PM2/nginx/env
 * details that belong to the TypeScript engine. `crates/pg-deploy-plan/tests/planner_parity.rs`
 * compares the same projection from `pgctl plan`.
 */
import fs from "node:fs";
import path from "node:path";

import { loadDeployConfig } from "../../../deploy/lib/configSchema";
import { planHosts } from "../../../deploy/lib/hostPlanner";

const [envFile, outFile] = process.argv.slice(2);
if (!envFile || !outFile) {
  console.error("usage: planner-fixture.ts <deploy.env> <out.json>");
  process.exit(2);
}

const source = fs.readFileSync(envFile, "utf8");
const loaded = loadDeployConfig(source);
if (!loaded.ok) {
  console.error(`${envFile} does not load: ${loaded.problems.join("; ")}`);
  process.exit(1);
}

const plan = planHosts(loaded.config);

const computeRoles = new Set(["core", "admin", "merchant", "checkout", "fake-rails"]);
const services: Array<{
  name: string;
  port: number;
  role: string;
  sshHost: string;
  sshPort: number;
  privateIp: string;
  nodeId: string;
}> = [];
for (const host of plan.hosts) {
  for (const service of host.services) {
    if (!computeRoles.has(service.role)) continue;
    services.push({
      name: service.name,
      port: service.port,
      role: service.role,
      sshHost: host.ssh.host,
      sshPort: host.ssh.port,
      privateIp: service.privateIp,
      nodeId: service.nodeId,
    });
  }
}
services.sort((left, right) => left.name.localeCompare(right.name));

const projection = {
  generator: "deploy/lib/hostPlanner.ts planHosts",
  source: path.basename(envFile),
  topology: plan.topology,
  hosts: plan.hosts.map((host) => ({
    key: host.key,
    roles: host.roles,
    deployOrder: host.deployOrder,
  })),
  services,
  database: {
    host: plan.database.host,
    port: plan.database.port,
    name: plan.database.name,
    user: plan.database.user,
  },
  backup: {
    enabled: plan.backup.enabled,
    daemonPort: plan.backup.daemonPort,
  },
};

fs.mkdirSync(path.dirname(outFile), { recursive: true });
fs.writeFileSync(outFile, `${JSON.stringify(projection, null, 2)}\n`);
console.log(`${outFile}: ${services.length} service(s) on ${plan.hosts.length} host(s)`);
