import { buildCases, hashValue } from "./cases.mjs";
import { measure, records, peakRssBytes, currentRssBytes, cpuSeconds } from "./harness.mjs";

/** Shared case id -> each library's spelling of the same operation. */
const NAMES = {
  remeda: {
    chunk: "chunk", unique: "unique", flatten: "flat", zip: "zip",
    difference: "difference", intersection: "intersection",
    group_by: "groupBy", count_by: "countBy", unique_by: "uniqueBy",
    sum_by: "sumBy", partition: "partition", sort_by: "sortBy",
    deep_equal: "isDeepEqual", clone_deep: "clone",
    camel_case: "toCamelCase", kebab_case: "toKebabCase",
  },
  "es-toolkit": {
    chunk: "chunk", unique: "uniq", flatten: "flatten", zip: "zip",
    difference: "difference", intersection: "intersection",
    group_by: "groupBy", count_by: "countBy", unique_by: "uniqBy",
    sum_by: "sumBy", partition: "partition", sort_by: "sortBy",
    deep_equal: "isEqual", clone_deep: "cloneDeep",
    camel_case: "camelCase", kebab_case: "kebabCase",
  },
};

const N = 10000;

/**
 * `sortBy` is the one case whose *call shape* differs between the libraries:
 * remeda takes a key function, es-toolkit takes a list of criteria. Both sides'
 * Rust twins call the same shapes, so this is where the difference lives.
 */
function sortByCase(libName, lib) {
  const data = records(N, 8);
  if (libName === "remeda") {
    return measure(() => lib.sortBy(data, (x) => x.value), (out) => hashValue(0, out));
  }
  return measure(() => lib.sortBy(data, ["value"]), (out) => hashValue(0, out));
}

/**
 * Dispatches the three subcommands: `list <lib>` prints case names, `run <lib> <case>`
 * runs one case and prints its JSON result, and `baseline <lib>` reports footprint only.
 */
export function runCase(cmd, libName, lib, caseName) {
  if (cmd === "baseline") {
    const cpu = cpuSeconds();
    console.log(JSON.stringify({
      kind: "baseline",
      peak_rss_bytes: peakRssBytes(),
      rss_bytes: currentRssBytes(),
      cpu_user_s: cpu.user,
      cpu_sys_s: cpu.sys,
    }));
    return;
  }

  const cases = buildCases(lib, NAMES[libName]);
  cases.sort_by = () => sortByCase(libName, lib);

  if (cmd === "list") {
    for (const name of Object.keys(cases)) console.log(name);
    return;
  }

  const run = cases[caseName];
  if (!run) {
    console.error(`unknown case: ${caseName}`);
    process.exit(2);
  }
  const m = run();
  const cpu = cpuSeconds();
  console.log(JSON.stringify({
    kind: "result",
    case: caseName,
    ...m,
    peak_rss_bytes: peakRssBytes(),
    rss_bytes: currentRssBytes(),
    cpu_user_s: cpu.user,
    cpu_sys_s: cpu.sys,
  }));
}
