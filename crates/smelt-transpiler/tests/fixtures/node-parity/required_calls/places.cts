import type * as M from "./m.ts";
function twice(): void { for (let i = 0; i < 2; i++) { try { require("./bad.ts"); } catch (e) { console.log((e as Error).message); } } }
twice();
class Holder { m = require("./d.ts"); read(): string { return this.m.named; } }
console.log(new Holder().read());
const table: Record<string, () => unknown> = { m: () => require("./m.ts").a, d: () => require("./d.ts").default };
for (const key of Object.keys(table)) console.log(key, table[key]());
const { a: first, count } = require("./m.ts") as typeof M;
console.log(first + count);
let mutable = require("./d.ts");
console.log(mutable.named, "named" in mutable, { ...mutable }.named);
mutable = { named: "other" };
console.log(mutable.named);
function pick(which: boolean) { return which ? require("./d.ts") : null; }
console.log(pick(true)?.named, pick(false)?.named);
const key = "a" as string;
console.log(require("./d.ts")[key], require("./d.ts")["named"]);
async function later(): Promise<number> { const m = require("./m.ts"); return m.up(1); }
later().then((n) => console.log("later", n));
if (typeof require !== "undefined") console.log("has require");
var events = require("events"), nodePath = require("path");
console.log(nodePath.basename("a/b.c"), new events.EventEmitter().listenerCount("x"));
export type T = M.Shape;
