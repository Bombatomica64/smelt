// A view declared wider than its object's own type may leave a value there
// that the type does not have. The object holds it, as in JavaScript.
interface Num { v: number; tag: string }
interface Wide { v: number | string }
interface Any1 { v: unknown }
interface Loose { v?: number | string }
function rename(o: Wide, next: number | string): number | string { o.v = next; return o.v; }
function peek(o: Any1): string { return typeof o.v; }
const n: Num = { v: 1, tag: "t" };
console.log(rename(n, "s"), peek(n), JSON.stringify(n), Object.keys(n).join());
console.log(n);
const held: Wide = n;
console.log(held.v, held === (n as Wide), "v" in n);
n.v = 5;
console.log(n.v, held.v, peek(n), JSON.stringify(n));
console.log(rename(n, 7), n.v + 1);
held.v = "again"; held.v = 9;
console.log(n.v, JSON.stringify(n));
// A deleted property is missing, and comes back last.
function drop(o: Loose): void { delete o.v; }
drop(n);
console.log("v" in held, held.v === undefined, JSON.stringify(n), Object.keys(n).join());
n.v = 2;
console.log(n.v, Object.keys(n).join());

// Null and undefined are two values.
interface Opt { v?: number }
interface OptNull { v?: number | null }
function nothing(o: OptNull): string { o.v = null; return `${o.v === null} ${o.v === undefined} ${"v" in o}`; }
const p: Opt = { v: 3 };
console.log(nothing(p), JSON.stringify(p));
p.v = undefined;
console.log(p.v, "v" in p, JSON.stringify(p));

// A class instance, and one of a subclass.
class Pt { v: number; constructor(v: number) { this.v = v; } twice(): number { return this.v * 2; } }
class Sub extends Pt { w = 1; }
const pt = new Pt(4);
console.log(rename(pt, "p"), JSON.stringify(pt));
console.log(pt);
pt.v = 6;
console.log(pt.twice(), JSON.stringify(pt));
const sub = new Sub(1);
const base: Pt = sub;
console.log(rename(sub, "q"), JSON.stringify(base));
base.v = 8;
console.log(sub.v, sub.twice());

// Through a generic view, whose argument the call states.
interface Slot<T> { v?: T }
interface Maybe { v?: number }
interface Pair<A> { v?: A; w: string }
function put<T>(o: Slot<T>, next: T): T | string { const old = o.v ?? "none"; o.v = next; return old; }
function look<T>(o: Slot<T>): unknown { return o.v; }
const m: Maybe = {};
console.log(put<number | string>(m, "s"), JSON.stringify(m), look<number | string>(m));
console.log(put<number | string>(m, 2), JSON.stringify(m), m.v);
console.log(put<number | null>(m, null), JSON.stringify(m), look<number | null>(m));
m.v = 4;
console.log(m.v, JSON.stringify(m));
const wide: Slot<number> = { v: 1 };
console.log(put<number | boolean>(wide, true), JSON.stringify(wide));
wide.v = 3;
console.log(wide.v, look(wide));
const q: Pair<number> = { v: 1, w: "w" };
console.log(put<number | string>(q, "z"), JSON.stringify(q));
q.v = 5;
console.log(q.v, q.w);
