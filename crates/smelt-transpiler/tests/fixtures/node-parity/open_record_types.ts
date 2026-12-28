interface Point { x: number; y: number } interface Open { [k: string]: number; x: number; y: number }
const p: Point = { x: 1, y: 2 }; const o: Open = { ...p, a: 3 }; console.log(Object.keys(o).join(), o.a! + o.x);
interface Named<T> { [k: string]: T | string; name: string } function named<T>(name: string, k: string, v: T): Named<T> { const n: Named<T> = { name }; n[k] = v; return n; }
const n = named<number>("n", "q", 1); n.r = 2; console.log(n.name.length, n.q, n["r"], Object.values(n).join()); const f = named<() => number>("f", "run", () => 3); const run = f["run"]; console.log(typeof run === "function" ? run() : run);
interface Base { [k: string]: number } interface More extends Base { x: number } interface Most extends More { z: number }
const t: Most = { z: 1, x: 2, y: 3 }; t.w = 4; const b: Base = t; b["x"] = 9; b.v = 5; console.log(t.x, t.v, JSON.stringify(t)); delete b["y"]; console.log("y" in t);
class Env { [name: string]: string; home = "/h"; } class Sub extends Env { shell = "sh"; [name: string]: string; } const e = new Sub(); e.path = "/p"; e["user"] = "u"; const hk: string = "home"; e[hk] = "/x";
console.log(e.home, e.path, e["user"], Object.keys(e).join(), JSON.stringify(e), e instanceof Env); delete e.path; console.log(e.path === undefined, "path" in e); for (const i in e) console.log(i, e[i]);
const seen: { home: string } = e; seen.home = "q"; const base: Env = e; base.late = "l"; console.log(e["home"], e.late, e === base);
interface Nest { [k: string]: Nest | number; depth: number } const nest: Nest = { depth: 0, inner: { depth: 1 } }; const inner = nest.inner; if (typeof inner === "object") { inner.leaf = 2; } console.log(JSON.stringify(nest));
interface Loose { [k: string]: unknown; id: number } const l: Loose = { id: 1, list: [1, 2], nil: null, un: undefined }; l.more = { a: 1 }; console.log(l.id + 1, JSON.stringify(l), Object.keys(l).join(), l.un);
type Data = { [k: `data-${string}`]: string; id: number }; const d: Data = { id: 1, "data-a": "x" }; d["data-b"] = "y"; const part = "a"; console.log(d[`data-${part}`], d["data-b"], d.id, Object.keys(d).join());
let maybe: Open | undefined; console.log(maybe?.["x"], maybe?.q); maybe = o; console.log(maybe?.["x"], maybe?.a); o.a++; o["a"] *= 2; o.b ??= 7; console.log(o.a, o.b);
