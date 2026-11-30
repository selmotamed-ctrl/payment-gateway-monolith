/**
 * Rust consumer fixtures for the golden vectors.
 *
 *   bun backend-rs/tools/golden/consumer-fixtures.ts --check   # default: fail on drift
 *   bun backend-rs/tools/golden/consumer-fixtures.ts --write   # rewrite the generated tables
 *
 * `check.ts` runs the same checks as part of the P0-T06 gate. A generated table is committed next
 * to its integration test so the consumer crate does not need a JSON parser it does not depend on.
 */

import { checkVectorBindings, writeGeneratedFixtures } from "./lib/consumer-fixtures.ts";

const wantsWrite = process.argv.includes("--write");

if (wantsWrite) {
  for (const path of writeGeneratedFixtures()) {
    console.log(`wrote ${path}`);
  }
}

const { lines, problems } = checkVectorBindings();
for (const line of lines) {
  console.log(line);
}

if (problems.length > 0) {
  console.error(`\nconsumer fixtures have drift (${problems.length} problem(s)):`);
  for (const problem of problems) {
    console.error(`  - ${problem}`);
  }
  process.exitCode = 1;
} else {
  console.log("\nconsumer fixtures are up to date");
}
