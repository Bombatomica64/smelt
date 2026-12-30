type In = { word: string; list: string[] };
type Rec = { name: string; tags: string[]; inner: In; pair: [string, string[]] };
const mk = (n: string): Rec => ({ name: n, tags: [n], inner: { word: n + "w", list: [n] }, pair: [n + "p", [n]] });
const len = (s: string): number => s.length;
const see = (i: In): string => i.word + i.list.join("+");
class Holder { a: any; r: Rec; constructor(r: Rec) { this.a = r; this.r = r; } }
class Point { constructor(public label: string, public inner: In) {} }
function par(r: Rec, b: any): string { const n = r.name; const i = r.inner; b.name = "P"; b.inner = { word: "PW", list: [] }; return n + see(i) + r.name + see(r.inner) + len(n); }
function parU(r: Rec, b: unknown): string { const n = r.name; if (b && typeof b === "object" && "name" in b) (b as Rec).name = "U"; return n + r.name + len(n); }
function gen<T extends { name: string }>(r: T, b: any): string { const n = r.name; b.name = "G"; return n + r.name + len(n); }
function rec(r: Rec, b: Record<string, any>): string { const n = r.name; b["name"] = "R"; return n + r.name + len(n); }
function un(r: Rec, b: Rec | number): string { const n = r.name; const i = r.inner; if (typeof b !== "number") { b.name = "N"; b.inner = { word: "NW", list: ["n"] }; } return n + see(i) + r.name + see(r.inner); }
function helper(b: any): void { b.name = "H"; b.inner.word = "HW"; b.pair[0] = "HP"; }
const cases: Record<string, () => string> = {
  local: () => { const r = mk("a"); const b: any = r; const n = r.name; const i = r.inner; b.name = "b"; b.inner = { word: "x", list: [] }; return n + see(i) + r.name + see(r.inner); },
  deep: () => { const r = mk("a"); const b: any = r; const w = r.inner.word; const i = r.inner; b.inner.word = "deep"; return w + see(i) + r.inner.word; },
  tuple: () => { const r = mk("a"); const b: any = r; const p = r.pair; const f = r.pair[0]; b.pair[0] = "t"; return f + p[0] + r.pair[0]; },
  tupleLocal: () => { const p: [string, string[]] = ["q", ["z"]]; const b: any = p; const f = p[0]; const l = p[1]; b[0] = "t"; b[1] = []; return f + l.join() + p[0] + p[1].length; },
  before: () => { const r = mk("a"); const n = r.name; const i = r.inner; const b: any = r; b.name = "bb"; b.inner = { word: "bw", list: [] }; return n + see(i) + r.name + see(r.inner); },
  reflect: () => { const r = mk("a"); const n = r.name; Reflect.set(r, "name", "rs"); return n + r.name + len(n); },
  assign: () => { const r = mk("a"); const b: any = r; const n = r.name; const i = r.inner; Object.assign(b, { name: "as", inner: { word: "aw", list: [] } }); return n + see(i) + r.name + see(r.inner); },
  assignTyped: () => { const r = mk("a"); const n = r.name; Object.assign(r, { name: "at" }); return n + r.name + len(n); },
  define: () => { const r = mk("a"); const n = r.name; Object.defineProperty(r, "name", { value: "d", writable: true, enumerable: true, configurable: true }); return n + r.name + len(n); },
  del: () => { const r = mk("a"); const b: any = r; const i = r.inner; delete b.inner; return see(i) + ("inner" in b); },
  cast: () => { const r = mk("a"); const n = r.name; (r as any).name = "c"; return n + r.name + len(n); },
  holder: () => { const r = mk("a"); const h = new Holder(r); const n = h.r.name; const i = r.inner; h.a.name = "h"; h.a.inner = { word: "hw", list: [] }; return n + see(i) + r.name + see(h.r.inner); },
  cls: () => { const p = new Point("l", { word: "w", list: ["k"] }); const b: any = p; const l = p.label; const i = p.inner; b.label = "L"; b.inner = { word: "W", list: [] }; return l + see(i) + p.label + see(p.inner); },
  map: () => { const r = mk("a"); const m = new Map<string, any>([["k", r]]); const n = r.name; const i = r.inner; m.get("k").name = "m"; m.get("k").inner = { word: "mw", list: [] }; return n + see(i) + r.name + see(r.inner); },
  arr: () => { const r = mk("a"); const xs: any[] = [r]; const n = r.name; const i = r.inner; xs[0].name = "x"; xs[0].inner = { word: "xw", list: [] }; return n + see(i) + r.name + see(r.inner); },
  clo: () => { const r = mk("a"); const b: any = r; const w = () => { b.name = "clo"; b.inner.word = "cw"; }; const n = r.name; const i = r.inner; w(); return n + see(i) + r.name; },
  helper: () => { const r = mk("a"); const n = r.name; const i = r.inner; const p = r.pair; helper(r); return n + see(i) + p[0] + r.name + r.pair[0]; },
  loop: () => { const r = mk("a"); const b: any = r; let o = ""; for (let k = 0; k < 3; k++) { const n = r.name; b.name = n + k; o += n + len(n); } return o + r.name; },
  spread: () => { const r = mk("a"); const c = { ...r }; const b: any = c; const i = c.inner; b.inner.word = "sp"; b.name = "sn"; return see(i) + r.inner.word + c.name + r.name; },
  mem: () => { const r = { name: "m", run(b: any): string { b.name = "after"; return this.name; } }; const n = r.name; return n + r.run(r) + r.name + len(n); },
  same: () => { const r = mk("a"); const s = r; const n = r.name; const i = r.inner; s.name = "s"; s.inner = { word: "sw", list: [] }; return n + see(i) + r.name + see(r.inner); },
  par: () => { const r = mk("a"); return par(r, r); },
  parU: () => { const r = mk("a"); return parU(r, r); },
  gen: () => { const r = mk("a"); return gen(r, r); },
  rec: () => { const r = mk("a"); return rec(r, r); },
  un: () => { const r = mk("a"); return un(r, r); },
};
for (const k of Object.keys(cases)) { let o: string; try { o = cases[k](); } catch (e) { o = "THROW " + String(e); } console.log(k, o); }
