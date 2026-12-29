import { createRequire } from "node:module";
import manifest from "../package.json" with { type: "json" };
import toolManifest from "@w/tool/package.json" with { type: "json" };
import list from "./lib/list.json" with { type: "json" };
import keys from "./lib/keys.json" with { type: "json" };
import { tool } from "@w/tool";
import { part } from "@w/tool/part";
import { how, only } from "dual";
import { condition } from "dual/condition";
import { twice } from "unbuilt";
import { inner } from "#inner";
import type { Shape } from "typed";
import { one } from "@/one";
import { two } from "@/deep/two.js";
import { one as again } from "one";

const require = createRequire(import.meta.url);

// JSON is read as what it holds.
const total = manifest.nested.list.reduce((sum, item) => sum + item, 0);
console.log(manifest.version, total, manifest.nested.on, manifest.nested.none);
console.log(toolManifest.version, list.map((item) => item.toUpperCase()).join());
console.log(JSON.stringify(manifest.nested), Object.keys(manifest).length);
console.log(require("./lib/list.json").length);
const loaded = await import("./lib/list.json", { with: { type: "json" } });
console.log(loaded.default[1]);
// A key that comes twice has its last value, and `__proto__` is one like the others.
console.log(JSON.stringify(keys), Object.keys(keys).join());
console.log(keys.a + 1, keys.b, keys.in.x, Object.hasOwn(keys, "__proto__"), "own" in keys);
console.log(JSON.stringify(require("./lib/keys.json")));

// A package says which file it is, by what asks and who.
const conditional = condition.toFixed(1);
console.log(tool, part, how, only + 1, conditional, twice(21), inner.length);
console.log(require("dual/asked").how);
const area = (shape: Shape) => shape.width * shape.height;
console.log(area({ width: 2, height: 3 }));

// The aliases of the project.
console.log(one, two(4), again);

// The checks it turns off.
function loose(a, b) {
  return a + b;
}
console.log(loose(1, 2), loose("a", "b"));
const table = { x: 1 };
const key: string = "x";
console.log(table[key]);
try {
  throw new Error("caught");
} catch (error) {
  console.log(error.message);
}
