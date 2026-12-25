// What takes any value of the declared type, on a property, a generic property,
// an element and an entry that a second name changed since the test.
interface Plain { v: number | string }
interface Box<T> { v: T }
class Cup<T> { constructor(public v: T) {} put(x: T): void { this.v = x; } }
const yes = [1].length === 1;
const taken = (x: number | string | boolean): string => typeof x;
const each = (...x: (number | string)[]): string => x.map((i) => typeof i).join();
function some(x?: number | string | null): string { return typeof x; }
function same<T>(x: T): T { return x; }
function asked(x: number | string, ask: (x: number | string) => string): string { return ask(x); }
let cell: number | string = 0;

interface Place { o: Plain; g: Box<number | string>; l: (number | string)[]; d: Record<string, number | string> }
function change(p: Place): void { p.o.v = "s"; p.g.v = "s"; p.l[0] = "s"; p.d["k"] = "s"; }
type Use = (o: Plain, g: Box<number | string>, l: (number | string)[], d: Record<string, number | string>, p: Place) => void;

const uses: [string, Use][] = [
  ["function value", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    console.log(taken(o.v), taken(g.v), taken(l[0]), taken(d["k"]));
  }],
  ["rest", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    console.log(each(o.v, g.v, l[0], d["k"]));
  }],
  ["optional parameter", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    console.log(some(o.v), some(g.v), some(l[0]), some(d["k"]));
  }],
  ["type argument", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    console.log(same<number | string>(o.v), same<number | string>(g.v), same<number | string>(l[0]), same<number | string>(d["k"]));
  }],
  ["method", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    const cup = new Cup<number | string>(o.v);
    const first = cup.v; cup.put(g.v);
    const second = cup.v; cup.put(l[0]);
    const third = cup.v; cup.put(d["k"]);
    console.log(first, second, third, cup.v);
  }],
  ["record", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    const a: Plain = { v: o.v }; const b: Box<number | string> = { v: g.v };
    const c: Record<string, number | string> = { a: l[0], b: d["k"] };
    console.log(a, b, c);
  }],
  ["list", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    const a: (number | string)[] = [o.v, g.v]; a.push(l[0]); a[3] = d["k"];
    console.log(a);
  }],
  ["map and set", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    const m = new Map<string, number | string>(); m.set("a", o.v); m.set("b", g.v);
    const s = new Set<number | string>(); s.add(l[0]); s.add(d["k"]);
    console.log([...m.values()], [...s]);
  }],
  ["variable", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    const a: number | string = o.v; const b: number | string = g.v; cell = l[0];
    console.log(a, b, cell);
  }],
  ["either", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    console.log(yes ? o.v : 2, yes ? g.v : 2, yes ? l[0] : 2, yes ? d["k"] : 2);
  }],
  ["test", (o, g, l, d, p) => {
    o.v = 0; g.v = 0; l[0] = 0; d["k"] = 0; change(p);
    console.log(o.v ? "t" : "f", !g.v, l[0] ? "t" : "f", !d["k"]);
  }],
  ["choice", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    console.log(o.v || 7, g.v && 7, l[0] == 1, d["k"] ?? 7);
    switch (o.v) { case 1: console.log("one"); break; default: console.log("other"); }
  }],
  ["whole object", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    console.log(JSON.stringify(o), JSON.stringify({ ...g }), JSON.stringify([...l]), JSON.stringify({ ...d }));
  }],
  ["try", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    try { console.log(o.v, taken(g.v), typeof l[0], `${d["k"]}`); } catch (e) { console.log("thrown"); }
  }],
  ["callback", (o, g, l, d, p) => {
    o.v = 1; g.v = 1; l[0] = 1; d["k"] = 1; change(p);
    const through = (x: Plain, ask: (x: number | string) => string): string => typeof x.v === "number" ? ask(x.v) : "text";
    console.log(asked(d["k"], (x) => typeof x), through(o, (x) => typeof x));
  }],
  ["entry", (o, g, l, d, p) => {
    d["k"] = 1; change(p);
    const a: Plain = { v: d["k"] }; const b: Box<number | string> = { v: d["k"] };
    const c: number | string = yes ? d["k"] : 2;
    const m = new Map<string, number | string>(); m.set("a", d["k"]);
    console.log(a, b, c, m.get("a"), taken(yes ? d["k"] : 2));
  }],
];
for (const [name, use] of uses) {
  const p: Place = { o: { v: 1 }, g: { v: 1 }, l: [1], d: { k: 1 } };
  const q: Place = { o: { v: 1 }, g: { v: 1 }, l: [1], d: { k: 1 } };
  console.log(name);
  use(p.o, p.g, p.l, p.d, p);
  use(p.o, p.g, p.l, p.d, q);
}

// A property that may be absent, tested present.
interface Maybe { v?: number | string }
function chosen(o: Maybe, p: Maybe): number | string { if (typeof o.v !== "number") return "no"; p.v = "s"; return o.v || 7; }
function tried(o: Maybe, p: Maybe): string { if (typeof o.v !== "number") return "no"; p.v = "s"; try { return taken(o.v); } catch (e) { return "thrown"; } }
function loose(o: Maybe, p: Maybe): boolean { if (typeof o.v !== "number") return false; p.v = "s"; return o.v == 1; }
const both = (): [Maybe, Maybe] => { const a: Maybe = { v: 1 }; return [a, a]; };
console.log(chosen(...both()), chosen({ v: 1 }, {}), chosen({ v: 0 }, {}));
console.log(tried(...both()), tried({ v: 1 }, {}), tried({ v: 0 }, {}));
console.log(loose(...both()), loose({ v: 1 }, {}), loose({ v: 0 }, {}));

// An inherited property, a generic base's too, and what an async function and a
// generator hand out.
class Base { w: number | string = 0; }
class Derived extends Base {
  keep(o: Plain, p: Plain): string { if (typeof o.v !== "number") return "no"; p.v = "s"; this.w = o.v; return typeof this.w; }
}
class Holder<T> { w: T; constructor(w: T) { this.w = w; } }
class Mixed extends Holder<number | string> {}
interface Counted extends Plain { n: number }
function inherited(o: Plain, p: Plain): string {
  if (typeof o.v !== "number") return "no";
  p.v = "s";
  const d = new Derived(); d.w = o.v;
  const m = new Mixed(1); m.w = o.v;
  const c: Counted = { v: o.v, n: 1 };
  return [d.w, m.w, c.v].map((x) => typeof x).join();
}
async function later(o: Plain, p: Plain): Promise<number | string> { if (typeof o.v !== "number") return "no"; p.v = "s"; return o.v; }
function* handed(o: Plain, p: Plain): Generator<number | string> { if (typeof o.v !== "number") return; p.v = "s"; yield o.v; }
for (const again of [true, false]) {
  const place = (): [Plain, Plain] => { const a: Plain = { v: 1 }; return [a, again ? a : { v: 1 }]; };
  console.log(inherited(...place()), new Derived().keep(...place()), [...handed(...place())].map((x) => typeof x).join());
  later(...place()).then((x) => console.log("async", typeof x));
}
