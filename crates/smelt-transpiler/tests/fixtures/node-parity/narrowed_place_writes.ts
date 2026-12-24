interface Wide { v: number | string }
// Other places.
function local(x: number | string): number | string { if (typeof x === "number") { x += 1; x++; x -= 3; x *= 2; const y = x++; return y + x; } x += "s"; return x; }
function item(xs: (number | string)[]): void { if (typeof xs[0] === "number") { xs[0] += 1; xs[0]++; xs[0] *= 2; } }
function entry(d: Record<string, number | string>): void { if (typeof d.k === "number") { d.k += 1; d.k++; } if (typeof d["m"] === "number") { d["m"] -= 1; } }
function chosen(d: Record<string, number | string>, key: string): void { if (typeof d[key] === "number") { d[key] += 1; } }
function indexed(xs: (number | string)[], i: number): void { if (typeof xs[i] === "number") { xs[i] += 1; } }
console.log(local(3), local("a"));
const xs: (number | string)[] = [3, "b", 4]; item(xs); indexed(xs, 2); indexed(xs, 1); console.log(JSON.stringify(xs));
const d: Record<string, number | string> = { k: 3, m: 9, t: "c", n: 1 }; entry(d); chosen(d, "n"); chosen(d, "t"); console.log(JSON.stringify(d));
// Nested, `this`, private and module places.
interface Outer { inner: Wide }
function nested(o: Outer): void { if (typeof o.inner.v === "number") { o.inner.v += 1; o.inner.v--; o.inner.v *= 4; } }
const outer: Outer = { inner: { v: 3 } }; nested(outer); console.log(outer.inner.v);
class Count {
  n: number | string = 3; #p: number | string = 5; static s: number | string = 7;
  up(): void { if (typeof this.n === "number") { this.n += 1; this.n++; } if (typeof this.#p === "number") { this.#p += 1; this.#p++; } if (typeof Count.s === "number") { Count.s += 1; Count.s++; } }
  show(): string { return `${this.n} ${this.#p} ${Count.s}`; }
}
const c = new Count(); c.up(); console.log(c.show());
let shared: number | string = 3;
function touch(): void { if (typeof shared === "number") { shared += 1; shared++; } }
touch(); console.log(shared);
// Other narrowings.
function early(o: Wide): void { if (typeof o.v !== "number") return; o.v += 1; o.v++; }
function anded(o: Wide): boolean { return typeof o.v === "number" && (o.v += 1) > 3 && o.v++ > 3; }
function picked(o: Wide): number { return typeof o.v === "number" ? (o.v += 1) : -1; }
function looped(o: Wide): void { while (typeof o.v === "number" && o.v < 9) o.v += 2; }
function exact(o: Wide): void { if (o.v === 3) { o.v += 1; } }
function assigned(o: Wide): void { o.v = 10; o.v += 1; o.v++; }
function switched(o: Wide): void { switch (typeof o.v) { case "number": o.v += 1; break; case "string": o.v += "?"; break; } }
{ const n: Wide = { v: 3 }; const a = anded(n); const t: Wide = { v: "t" }; const b = anded(t); console.log("anded", a, n.v, b, t.v); }
{ const n: Wide = { v: 3 }; const a = picked(n); const t: Wide = { v: "t" }; const b = picked(t); console.log("picked", a, n.v, b, t.v); }
{ const n: Wide = { v: 3 }; early(n); const t: Wide = { v: "t" }; early(t); console.log("early", n.v, t.v); }
{ const n: Wide = { v: 3 }; looped(n); const t: Wide = { v: "t" }; looped(t); console.log("looped", n.v, t.v); }
{ const n: Wide = { v: 3 }; exact(n); const t: Wide = { v: "t" }; exact(t); console.log("exact", n.v, t.v); }
{ const n: Wide = { v: 3 }; assigned(n); const t: Wide = { v: "t" }; assigned(t); console.log("assigned", n.v, t.v); }
{ const n: Wide = { v: 3 }; switched(n); const t: Wide = { v: "t" }; switched(t); console.log("switched", n.v, t.v); }
type Shape = { kind: "num"; v: number } | { kind: "text"; v: string };
function tagged(s: Shape): void { if (s.kind === "num") { s.v += 1; s.v++; } else { s.v += 1; } }
const sn: Shape = { kind: "num", v: 3 }, st: Shape = { kind: "text", v: "t" }; tagged(sn); tagged(st); console.log(JSON.stringify([sn, st]));
