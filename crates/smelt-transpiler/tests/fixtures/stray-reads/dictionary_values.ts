// The write through a dictionary, optional values, and records in a dictionary.
type Num = { a: number; b: number };
type D = Record<string, number>;
type W = Record<string, number | string>;
function put(d: W, k: string, v: number | string): void { d[k] = v; }
function report(label: string, run: () => string): void {
  try { console.log(label, run()); } catch (e) { console.log(label, (e as Error).name, (e as Error).message); }
}
function get(d: D, k: string): string { return String(d[k]); }
function sum(d: D): string { let all = 0; for (const v of Object.values(d)) all += v; return String(all); }
report("property", () => { const n: Num = { a: 1, b: 2 }; put(n, "a", "t"); return String(n.a + 1); });
report("dictionary", () => { const n: Num = { a: 1, b: 2 }; put(n, "a", "t"); return get(n, "a"); });
report("dictionary b", () => { const n: Num = { a: 1, b: 2 }; put(n, "a", "t"); return get(n, "b"); });
report("sum", () => { const n: Num = { a: 1, b: 2 }; put(n, "b", 5); return sum(n); });
report("added", () => { const n: Num = { a: 1, b: 2 }; put(n, "c", 5); return sum(n) + get(n, "c"); });
report("added text", () => { const n: Num = { a: 1, b: 2 }; put(n, "c", "x"); return get(n, "c"); });
report("printed", () => { const n: Num = { a: 1, b: 2 }; put(n, "c", "x"); return JSON.stringify(n); });

type Opt = { a?: number; b?: number };
interface WideOpt { a?: number | string | null; b?: number }
function setOpt(o: WideOpt, v: number | string | null | undefined): void { o.a = v; }
type OD = Record<string, number | undefined>;
function read(d: OD): string { return String(d.a) + (d.a === undefined ? " none" : " some"); }
for (const v of [3, "t", null, undefined]) report("optional", () => { const o: Opt = { a: 1 }; setOpt(o, v); return read(o); });

type Inner = { n: number };
type Holder = { a: Inner; b: Inner };
interface WideHolder { a: Inner | string; b: Inner }
function swap(o: WideHolder, v: Inner | string): void { o.a = v; }
type RD = Record<string, Inner>;
function inner(d: RD, k: string): string { return String(d[k].n); }
report("record", () => { const h: Holder = { a: { n: 1 }, b: { n: 2 } }; swap(h, { n: 7 }); return inner(h, "a") + inner(h, "b"); });
report("record text", () => { const h: Holder = { a: { n: 1 }, b: { n: 2 } }; swap(h, "t"); return inner(h, "b") + inner(h, "a"); });

