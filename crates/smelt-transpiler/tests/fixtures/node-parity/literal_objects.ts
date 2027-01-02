// A literal passed to a method keeps its own methods, getters and objects, is the object
// the callee keeps and writes later, and holds every key its source gives it.
interface M { n: number; inc(): number; label?: string }
interface G { readonly full: string; first: string }
class K {
  m: M | undefined; gs: G[] = []; ds: { n: number; tags: string[] }[] = [];
  keep(m: M): number { this.m = m; return m.inc(); }
  again(): number { return this.m!.inc() + this.m!.n; }
  get(g: G): string { this.gs.push(g); return g.full; }
  rename(s: string): string { const g = this.gs[this.gs.length - 1]!; g.first = s; return g.full; }
  hold(d: { n: number; tags: string[] }): void { this.ds.push(d); }
  bump(): string { for (const d of this.ds) { d.n++; d.tags.push("t"); } return JSON.stringify(this.ds); }
  call(h: { run: (x: number) => number; base: number }): number { return h.run(h.base); }
}
const k = new K();
console.log(k.keep({ n: 1, inc() { this.n++; return this.n; } }), k.again(), k.again());
let hits = 0;
console.log(k.get({ first: "a", get full() { hits++; return this.first + "!"; } }), k.rename("b"), k.rename("c"), hits);
const tags = ["x"]; const d = { n: 1, tags };
k.hold(d); k.hold({ n: 5, tags }); k.hold({ ...d });
console.log(k.bump(), d.n, tags.join());
let base = 2;
console.log(k.call({ base: 3, run: (x) => x * base }), (base = 10, k.call({ base, run(x) { return x + this.base; } })));
class Owner { v = 4; k = new K(); go(): number { return this.k.call({ base: this.v, run: (x) => x + this.v++ }) + this.v; } }
console.log(new Owner().go());
interface A { a: number; b?: string }
function show(x: A): string { return `${JSON.stringify(x)} ${Object.keys(x).join()} ${"z" in x}`; }
class C {
  kept: A[] = [];
  show(x: A): string { this.kept.push(x); console.log(x); return show(x); }
  nested(x: { a: number; part: A }): string { return show(x.part); }
  listed(xs: A[]): string { return xs.map(show).join("|"); }
}
const c = new C();
const wide = { a: 1, z: 2 };
const part: { z: number; a?: number } = wide;
console.log(c.show({ ...wide }), c.show({ ...wide, a: 5 }), c.show({ ...wide, b: "b" }));
console.log(c.show({ a: 9, ...part }), c.show({ ...part, a: 9 }));
console.log(c.nested({ a: 1, part: { a: 9, ...part } }), c.listed([{ a: 2 }, { a: 9, ...part }]));
console.log(c.show(wide.a > 0 ? { ...wide } : { a: 3 }), c.show(wide.a > 5 ? { ...wide } : { a: 3 }));
const key = "z" as string;
console.log(c.show({ a: 1, [key]: 3 }), c.kept.length);
