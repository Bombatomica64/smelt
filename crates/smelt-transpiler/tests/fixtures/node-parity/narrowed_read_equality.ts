// `===` compares what two places hold now, also when a test narrowed both.
type Pt = { x: number };
interface Plain { v: number | string }
interface Wide { v: number | string | boolean }
interface Maybe { v?: number | string }
interface Obj { v: Pt | string }
interface Slot<T> { v: T | string }
const say = (name: string, run: () => string): void => { try { console.log(name, run()); } catch (e) { console.log(name, (e as Error).name); } };
function same(o: Plain, p: Plain, a: Plain, b: Plain): string {
  if (typeof o.v !== "number" || typeof p.v !== "number") return "no";
  a.v = "s"; b.v = "s";
  return `${o.v === p.v} ${o.v !== p.v} ${o.v == p.v}`;
}
function wider(o: Plain, p: Wide, a: Plain, b: Wide): string {
  if (typeof o.v !== "number" || typeof p.v !== "number") return "no";
  a.v = "s"; b.v = "s";
  return `${o.v === p.v} ${p.v === o.v} ${o.v !== p.v}`;
}
function maybe(o: Maybe, p: Plain, a: Maybe, b: Plain): string {
  if (typeof o.v !== "number" || typeof p.v !== "number") return "no";
  delete a.v; b.v = "s";
  return `${o.v === p.v} ${p.v !== o.v}`;
}
function objects(o: Obj, p: Obj, a: Obj, b: Obj, to: Pt | string): string {
  if (typeof o.v === "string" || typeof p.v === "string") return "no";
  a.v = to; b.v = to;
  return `${o.v === p.v} ${o.v !== p.v}`;
}
function generic(o: Slot<number>, p: Plain, a: Slot<number>, b: Plain): string {
  if (typeof o.v !== "number" || typeof p.v !== "number") return "no";
  a.v = "s"; b.v = "s";
  return `${o.v === p.v} ${o.v !== p.v}`;
}
function items(o: (number | string)[], d: Record<string, number | string>, a: (number | string)[], b: Record<string, number | string>): string {
  if (typeof o[0] !== "number" || typeof d["k"] !== "number") return "no";
  a[0] = "s"; b["k"] = "s";
  return `${o[0] === d["k"]} ${o[0] !== d["k"]} ${o[0] === o[0]}`;
}
for (const again of [true, false]) {
  const o: Plain = { v: 1 }; const p: Plain = { v: 1 }; const z: Plain = { v: 1 };
  say("same", () => same(o, p, again ? o : z, again ? p : z)); o.v = 1; p.v = 1;
  say("one", () => same(o, p, again ? o : z, z)); o.v = 1; p.v = 1;
  const w: Wide = { v: 1 }; const y: Wide = { v: 2 };
  say("wider", () => wider(o, w, again ? o : z, again ? w : y)); o.v = 1; p.v = 1;
  const m: Maybe = { v: 1 }; say("maybe", () => maybe(m, p, again ? m : {}, again ? p : z)); p.v = 1;
  const pt: Pt = { x: 1 }; const q: Obj = { v: pt }; const r: Obj = { v: pt }; const s: Obj = { v: { x: 1 } };
  say("objects", () => objects(q, r, again ? q : { v: "" }, again ? r : { v: "" }, "t"));
  say("copies", () => objects({ v: pt }, s, { v: "" }, { v: "" }, "t"));
  const g: Slot<number> = { v: 1 }; say("generic", () => generic(g, p, again ? g : { v: 1 }, again ? p : z)); p.v = 1;
  const l = [1] as (number | string)[]; const d: Record<string, number | string> = { k: 1 };
  say("items", () => items(l, d, again ? l : [1], again ? d : { k: 1 }));
}
