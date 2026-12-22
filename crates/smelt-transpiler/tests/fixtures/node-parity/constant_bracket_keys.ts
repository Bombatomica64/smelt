// `h["run"]`, and `h[KEY]` with a constant key, are the property `h.run`: read, written,
// called, deleted and destructured.
import { NAME, Keys } from "./names.ts";
type F = (n: number) => number;
const KEY = "run"; const COUNT = "count";
interface Handlers { run?: F; stop?: F; count: number }
const h: Handlers = { run: (n) => n + 1, count: 2 };
console.log(h[KEY]!(2));
console.log(h[KEY]?.(3));
h[KEY] = (n) => n * 2;
console.log(h[KEY]!(4), h.run!(4));
const h2: Handlers = { count: 1 };
try { console.log(h2[KEY]!(2)); } catch (e) { console.log(e instanceof TypeError); }
console.log(KEY in h2, h2[KEY] === undefined);
console.log(h[COUNT] + 1);
h[COUNT] += 5;
h[COUNT]++;
console.log(h.count);
class Bag { [key: string]: number; }
const bag = new Bag();
bag[KEY] = 7;
console.log(bag[KEY], bag["run"]);
const rec: Record<string, number> = { run: 1 };
console.log(rec[KEY]);
const { [KEY]: picked } = h;
console.log(picked!(5));
delete h[KEY];
console.log(h.run === undefined);
function members(): void {
interface Shape { kind: "a" | "b"; run?: F; size: number; tags: string[] }
class Counter {
  private hidden = 3;
  count = 0;
  step = (by: number): number => { this.count += by; return this.count; };
  get twice(): number { return this.count * 2; }
  set twice(value: number) { this.count = value / 2; }
  bump(by: number): number { this.count += by; return this.count; }
}
const c = new Counter();
console.log(c["bump"](2), c["twice"], c["hidden"]);
c["twice"] = 10;
console.log(c.count, c["count"]++, --c["count"], c.count);
c["count"] -= 1;
console.log(c["count"]);
console.log(c["step"](3));
c["step"] = (by) => by * 100;
console.log(c.step(3), c["step"](4));
const s: Shape = { kind: "a", size: 1, tags: [] };
s[NAME] = 9;
s[Keys.Tags].push("x");
console.log(s.size, s[NAME], s[Keys.Tags], s["tags"]["length"], s["tags"][0]);
s["run"] ??= (n) => n + 1;
console.log(s["run"](1), s?.["run"]?.(2));
s["kind"] = "b";
if (s["kind"] === "b") console.log("narrowed", s[`kind`]);
function maybe(on: boolean): Shape | undefined { return on ? s : undefined; }
console.log(maybe(true)?.["size"], maybe(false)?.["size"], maybe(true)!["size"]);
delete s["run"];
console.log("run" in s, s["run"] === undefined);
const both: { a: number } | { a: string; b: number } = Math.random() < 2 ? { a: 1 } : { a: "s", b: 2 };
console.log(both["a"]);
const loose: Record<string, number> = { size: 4 };
console.log(loose[NAME], loose["none"]);
loose["none"] = 5;
loose[NAME]++;
console.log(loose);
const fixed: Record<"x" | "y", number> = { x: 1, y: 2 };
fixed["x"] += 10;
console.log(fixed["x"], fixed);
const odd = { "a-b": 1, size: 2 };
odd["a-b"] = 3;
console.log(odd["a-b"], odd);
const { [NAME]: taken } = s;
console.log(taken, { [NAME]: 1 });
}
members();
