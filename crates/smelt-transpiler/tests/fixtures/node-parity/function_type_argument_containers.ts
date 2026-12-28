// A container of functions that a record at a function type holds is one object, read and written from inside
// the record, through another name, and in a function it is passed to.
type F = () => number;
class Reg<T> {
  m = new Map<string, T>(); s = new Set<T>(); d: Record<string, T> = {}; l: T[] = []; n = new Map<string, T[]>(); v?: T;
  add(k: string, v: T): void { this.m.set(k, v); this.s.add(v); this.d[k] = v; this.l.push(v); const a = this.n.get(k) ?? []; a.push(v); this.n.set(k, a); }
}
const one: F = () => 1;
const r = new Reg<F>();
r.add("a", one); r.m.set("b", () => 2).set("bb", one); r.m.delete("bb"); r.s.add(one); r.s.add(() => 3); r.d["c"] = () => 4; r.l.push(() => 5); r.v = one;
console.log(r.m.size, r.s.size, Object.keys(r.d).join(), r.l.length, r.m.get("b")?.(), r.d["c"]!(), r.l[1]!(), r.v());
console.log(r.s.has(one), r.m.has("a"), r.m.delete("a"), r.m.size);
const m = r.m; m.set("z", one); console.log(r.m.size, m === r.m);
const s = r.s; s.add(() => 6); console.log(r.s.size, s === r.s);
const d = r.d; d["q"] = one; r.d["w"] = one; console.log(Object.keys(r.d).join(), Object.keys(d).join(), d === r.d);
const l = r.l; l.push(one); console.log(r.l.length, l === r.l);
const a = r.n.get("a"); a?.push(() => 9); console.log(r.n.get("a")?.length, r.n.get("a")?.map((g) => g()).join());
for (const [k, g] of r.m) console.log(k, g());
for (const g of r.s) console.log(g());
r.m.forEach((g, k) => console.log(k, g()));
function put(into: Map<string, F>): number { into.set("run", () => 8); return into.size; }
console.log(put(r.m), r.m.size);
const later = (): number => m.size;
m.clear(); console.log(later(), r.m.size, [...r.s].length, r.l.map((g) => g()).join());

// The same in interfaces, which the program builds itself
interface Kept<T> { t: Set<T>; d: Record<string, T>; l: T[] }
const kept: Kept<F> = { t: new Set(), d: {}, l: [] };
const t = kept.t; t.add(one); kept.t.add(one); kept.t.add(() => 4); console.log(t === kept.t, t.size, kept.t.has(one), [...t].map((g) => g()).join());
const kd = kept.d; kd["a"] = () => 7; kept.d["b"] = () => 8; console.log(kd === kept.d, Object.keys(kept.d).join(), kd["b"]!(), kept.d["a"]!());
const kl = kept.l; kl.push(() => 7); kept.l.push(() => 8); console.log(kl === kept.l, kl.length, kept.l[0]!(), kl[1]!());
interface In<T> { v: T; l: T[] }
interface Out<T> { i: In<T>; ls: In<T>[]; o?: T }
const out: Out<F> = { i: { v: one, l: [one] }, ls: [] };
const inner = out.i; inner.v = () => 2; out.ls.push(inner); inner.l.push(() => 3);
console.log(out.i.v(), out.ls[0]!.v(), out.ls[0]!.l.length, out.ls[0] === inner, out.o === undefined);
out.o = one; console.log(out.o());
