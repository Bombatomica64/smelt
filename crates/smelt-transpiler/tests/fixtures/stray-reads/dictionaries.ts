// A `Record<string, number>` over an object a wider view left with a string.
type Num = { a: number; b: number };
interface Wide { a: number | string; b: number }
function rename(o: Wide): void { o.a = "s"; }
function report(label: string, run: () => string | number): void {
  try { console.log(label, run()); } catch (e) { console.log(label, (e as Error).name, (e as Error).message); }
}
type D = Record<string, number>;
function readA(d: D): number { return d.a; }
function named(d: D): number { return d.a + 1; }
function keyed(d: D, k: string): number { return d[k] + 1; }
function values(d: D): number { let sum = 0; for (const v of Object.values(d)) sum += v; return sum; }
function entries(d: D): number { let sum = 0; for (const [, v] of Object.entries(d)) sum += v; return sum; }
function forin(d: D): number { let sum = 0; for (const k in d) sum += d[k]; return sum; }
function fallback(d: D): number { return d.a ?? 0; }
function spread(d: D): number { const c: D = { ...d }; return c.a; }
function spreadOther(d: D): number { const c: D = { ...d }; return c.b; }
function rest(d: D): number { const { a, ...others } = d; return others.b; }
function other(d: D): number { return d.b; }
function keys(d: D): string { return ("a" in d) + " " + Object.keys(d).join() + " " + Object.keys(d).length; }
function json(d: D): string { return JSON.stringify(d); }
function truthy(d: D): string { return d.a ? "yes" : "no"; }
function missing(d: D): string { return d.z === undefined ? "none" : "some"; }
function add(d: D): number { d.a += 1; return d.b; }
function bump(d: D): number { d.a++; return d.b; }
function mapped(d: D): string { return Object.values(d).map((v) => v * 2).join(); }
function fromEntries(d: D): number { return Object.fromEntries(Object.entries(d)).a; }
function assign(d: D): number { return Object.assign({} as D, d).a; }
function write(d: D): number { d.a = 9; return d.a; }
for (const wide of [false, true]) {
  const fresh = (): Num => { const n: Num = { a: 1, b: 2 }; if (wide) rename(n); return n; };
  report("readA", () => readA(fresh()));
  report("named", () => named(fresh()));
  report("keyed", () => keyed(fresh(), "a"));
  report("values", () => values(fresh()));
  report("entries", () => entries(fresh()));
  report("forin", () => forin(fresh()));
  report("fallback", () => fallback(fresh()));
  report("spread", () => spread(fresh()));
  report("spreadOther", () => spreadOther(fresh()));
  report("rest", () => rest(fresh()));
  report("other", () => other(fresh()));
  report("keys", () => keys(fresh()));
  report("json", () => json(fresh()));
  report("truthy", () => truthy(fresh()));
  report("missing", () => missing(fresh()));
  report("add", () => add(fresh()));
  report("bump", () => bump(fresh()));
  report("mapped", () => mapped(fresh()));
  report("fromEntries", () => fromEntries(fresh()));
  report("assign", () => assign(fresh()));
  report("write", () => write(fresh()));
}
