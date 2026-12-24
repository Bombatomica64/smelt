// Slots whose type has no `undefined`, and three that have it.
class Q { n = 1; constructor(public h: H) {} }
interface Box { q: Q }
class H { q!: Q; k?: Q[];
  ret(): Q { return this.q; }
  list(): number { const l: Q[] = [this.q]; return l.length; }
  map(): number { const l = new Map<string, Q>(); l.set("a", this.q); return l.size; }
  arg(): string { return take(this.q); }
  par(): number { return count(this.q, 2); }
  rec(): string { const b: Box = { q: this.q }; return typeof b.q; }
  arr(): string { const f = (x: Q) => typeof x; return f(this.q); }
  opt(): string { const u: Q | undefined = this.q; return typeof u; }
  any(): string { const u: unknown = this.q; return typeof u; }
  json(): string { return JSON.stringify({ a: 1, q: this.q === undefined }); }
}
function count(q: Q, n: number): number { return n; }
function take(q: Q): string { return q === undefined ? "none" : "some"; }
const h = new H();
for (const [n, f] of [["ret", () => typeof h.ret()], ["list", () => h.list()], ["map", () => h.map()], ["arg", () => h.arg()], ["par", () => h.par()], ["rec", () => h.rec()], ["arr", () => h.arr()], ["opt", () => h.opt()], ["any", () => h.any()], ["json", () => h.json()]] as [string, () => string | number][]) {
  try { console.log(n, f()); } catch (e) { console.log(n, String(e)); }
}
