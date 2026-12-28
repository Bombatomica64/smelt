import { log } from "./log.ts";
import { eager } from "./eager.ts";

log("main start " + eager);
async function main() {
  const m = await import("./lazy.ts");
  log("loaded " + m.count);
  m.bump();
  m.bump();
  log("live " + m.count);
  const s = new m.Shape(3);
  log("area " + s.area() + " " + (s instanceof m.Shape));
  log("generic " + m.first(["a", "b"]) + m.first([1, 2]));
  const { double, Shape: Renamed, count } = await import("./lazy.ts");
  log("destructured " + double(21) + " " + new Renamed(2).area() + " " + count);
  const again = await import("./lazy.ts");
  log("same " + (again === m));
  await import("./lazy.ts").then(({ double, bump }) => { bump(); log("then " + double(4)); });
  const n = await import("./lazy.ts").then((x) => x.count + 1);
  log("n " + n);
  log("default " + m.default + " " + (await import("./lazy.ts")).default);
  const e = await import("./eager.ts");
  log("eager again " + e.eager);
  log("keys " + Object.keys(await import("./plain.ts")).join());
  const p = await import("./plain.ts");
  log("spread " + JSON.stringify({ ...p }) + ("a" in p));
}
log("before call");
await main();

// The type of a module's namespace.
type Forms = typeof import("./shape.ts");
let mod: Forms | undefined;
async function load(): Promise<Forms> {
  mod ??= await import("./shape.ts");
  return mod;
}
const take = (m: typeof import("./shape.ts"), k: number) => m.a + m.n * k;
class Holder { m?: Forms; async go() { this.m = await load(); return this.m.n; } }
console.log("start", mod?.a);
const m = await load();
console.log(mod?.a, take(m, 2), take(await load(), 3));
const h = new Holder();
console.log(await h.go(), h.m?.a);
m.setLate("set");
console.log(m.late, m.n, m.obj.deep.list.length, m.Kind.Two, m.show({ x: 3 }));
const [one, two] = await Promise.all([import("./shape.ts"), import("./other.ts")]);
console.log(one.a, two.o, new one.default().hello());
const p: import("./shape.ts").Point = { x: 9 };
console.log(m.show(p));
const loaders = { shape: () => import("./shape.ts"), other: () => import("./other.ts") };
console.log((await loaders.other()).o, (await loaders.shape()).n);
const { a, n: renamed, obj: { deep } } = await import("./shape.ts");
console.log(a, renamed, deep.list);
import("./other.ts").then(({ o }) => console.log("then", o)).finally(() => console.log("fin"));
const f = async (flag: boolean) => (flag ? await import("./other.ts") : undefined)?.o;
console.log(await f(true), await f(false));
const none: Holder | undefined = [h].find((x) => x.m === undefined);
console.log(none?.m?.a, [h].find((x) => x.m !== undefined)?.m?.obj.deep.list[1]);
if (h.m) console.log(h.m.n, h.m!.a, h.m["a"]);
const mods = [m, await load()];
console.log(mods.length, mods[0].a, mods.map((x) => x.n));
const byName = new Map<string, Forms>([["s", m]]);
console.log(byName.get("s")?.a, byName.get("t")?.a);

// A type of a module that is never evaluated.
const point: import("./types.ts").Point = { x: 1 };
const held: import("./types.ts").Box<import("./types.ts").Point> = { held: point };
const inner: import("./types.ts").In.Deep = { d: "d" };
const table: typeof import("./types.ts").table = { a: 3 };
function value(c: import("./types.ts").C): number { return c.v; }
console.log(point.x, held.held.x, inner.d, value.length, table.a);
