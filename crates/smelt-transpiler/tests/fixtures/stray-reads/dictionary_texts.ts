// A `Record<string, string>` over a property left a string, a number, a boolean and `null`. Node prints most of these reads.
type Texts = { a: string; b: string };
interface Wide { a: string | number | boolean | null; b: string }
function put(o: Wide, v: string | number | boolean | null): void { o.a = v; }
type S = Record<string, string>;
function report(label: string, run: () => string | number): void {
  try { console.log(label, run()); } catch (e) { console.log(label, (e as Error).name, (e as Error).message); }
}
function named(d: S): string { return d.a + "!"; }
function keyed(d: S, k: string): string { return d[k] + "!"; }
function values(d: S): string { return Object.values(d).join("|"); }
function entries(d: S): string { let all = ""; for (const [k, v] of Object.entries(d)) all += k + v; return all; }
function upper(d: S): string { return d.a.toUpperCase(); }
function spread(d: S): string { const c: S = { ...d }; return c.a; }
function fallback(d: S): string { return d.a ?? "none"; }
function forin(d: S): string { let all = ""; for (const k in d) all += d[k]; return all; }
// A dictionary that holds what was written, seen at the wider type.
type W = Record<string, number | string>;
function widened(d: W): string { return typeof d.a + " " + d.a; }
for (const v of ["t", 7, false, null]) {
  const fresh = (): Texts => { const n: Texts = { a: "x", b: "y" }; put(n, v); return n; };
  report("named", () => named(fresh()));
  report("keyed", () => keyed(fresh(), "a"));
  report("values", () => values(fresh()));
  report("entries", () => entries(fresh()));
  report("upper", () => upper(fresh()));
  report("spread", () => spread(fresh()));
  report("fallback", () => fallback(fresh()));
  report("forin", () => forin(fresh()));
  report("widened", () => widened(fresh()));
}
