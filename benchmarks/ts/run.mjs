/**
 * Node benchmark runner: one library, one case, one process.
 *
 *   node run.mjs list <lib>          -> print the case names this library can run
 *   node run.mjs run <lib> <case>    -> run one case, print a single JSON object
 *   node run.mjs baseline <lib>      -> import the library, do nothing, report footprint
 *
 * One case per process, deliberately: peak RSS is a process-lifetime high-water mark,
 * so running several cases in one process would attribute the largest case's memory to
 * all of them. It also gives every case a cold, unpolluted JIT — the same starting
 * conditions the Rust binary gets. The Rust runner has the same rule.
 */

import { runCase } from "./runner.mjs";

const VENDOR = {
  remeda: "./vendor/remeda.mjs",
  "es-toolkit": "./vendor/es-toolkit.mjs",
};

async function main() {
  const [cmd, libName, caseName] = process.argv.slice(2);
  if (!VENDOR[libName]) {
    console.error(`unknown library: ${libName}`);
    process.exit(2);
  }
  const lib = await import(VENDOR[libName]);

  runCase(cmd, libName, lib, caseName);
}

main().catch((error) => {
  console.error(error?.stack ?? String(error));
  process.exit(1);
});
