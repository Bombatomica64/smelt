// A dictionary view of an object that holds another type's value: what passes it on or prints it whole carries the value.
type Num = { a: number; b: number };
interface Wide { a: number | string; b: number }
function rename(o: Wide): void { o.a = "s"; }
function report(label: string, run: () => string): void {
  try { console.log(label, run()); } catch (e) { console.log(label, (e as Error).name, (e as Error).message); }
}
type D = Record<string, number>;
type W = Record<string, number | string>;
type U = Record<string, unknown>;
function json(d: D): string { return JSON.stringify(d); }
function nested(d: D): string { return JSON.stringify({ d, list: [d] }); }
function print(d: D): string { console.log(d); console.log([d]); return "printed"; }
function cloned(d: D): string { return JSON.stringify(structuredClone(d)); }
function cloneRead(d: D): string { return String(structuredClone(d).b); }
function wide(d: W): string { return typeof d.a + String(d.a) + Object.values(d).join("|"); }
function handed(d: D): string { return wide(d); }
function spreadWide(d: D): string { const c: W = { ...d }; return typeof c.a + String(c.a) + String(c.b); }
function spreadUnknown(d: D): string { const c: U = { ...d }; return typeof c.a + String(c.a); }
function spreadMore(d: D): string { const c: W = { z: "z", ...d, b: 7 }; return JSON.stringify(c); }
function assignWide(d: D): string { const c: W = { a: 0 }; Object.assign(c, d); return typeof c.a + String(c.a); }
function assignEmpty(d: D): string { const c = Object.assign({} as W, d); return typeof c.a + String(c.a); }
function assignUnknown(d: D): string { const c: U = {}; Object.assign(c, d); return typeof c.a + String(c.a); }
function has(d: D): string { return String("a" in d) + String(Object.hasOwn(d, "a")) + String(Object.keys(d).length); }
function removed(d: D): string { delete d.a; return JSON.stringify(d) + String(d.b); }
function removeOther(d: D): string { delete d.b; return JSON.stringify(d) + Object.keys(d).join(); }
function rewritten(d: D): string { d.a = 4; return JSON.stringify(d) + Object.values(d).join(); }
function other(d: D): string { let all = ""; for (const k in d) if (k !== "a") all += k + String(d[k]); return all; }
function same(d: D, e: D): string { return String(d === e); }
for (const changed of [false, true]) {
  const fresh = (): Num => { const n: Num = { a: 1, b: 2 }; if (changed) rename(n); return n; };
  report("json", () => json(fresh()));
  report("nested", () => nested(fresh()));
  report("print", () => print(fresh()));
  report("cloned", () => cloned(fresh()));
  report("cloneRead", () => cloneRead(fresh()));
  report("handed", () => handed(fresh()));
  report("spreadWide", () => spreadWide(fresh()));
  report("spreadUnknown", () => spreadUnknown(fresh()));
  report("spreadMore", () => spreadMore(fresh()));
  report("assignWide", () => assignWide(fresh()));
  report("assignEmpty", () => assignEmpty(fresh()));
  report("assignUnknown", () => assignUnknown(fresh()));
  report("has", () => has(fresh()));
  report("removed", () => removed(fresh()));
  report("removeOther", () => removeOther(fresh()));
  report("rewritten", () => rewritten(fresh()));
  report("other", () => other(fresh()));
  const n = fresh();
  report("same", () => same(n, n));
}
