// A record read whose key may be missing, through the operators and calls that
// carry its value on: `||`, `??`, a ternary, a type parameter, a bound function,
// a callback's result, and a `catch` or `typeof` that follows.
// A record kept erased by a local
function read(value: unknown, key: string): unknown { return (value as Record<string, unknown>)[key]; }
function bagRead(): string { const bag: Record<string, number> = {}; const names: string[] = ["k1", "k2"]; bag["k1"] = 4; const a = read(bag, "k1"); return String(bag[names[0]]) + String(bag[names[1]]) + String(a); }
console.log(bagRead());
// Null-able values
const nul: Record<string, { n: number } | null> = { a: { n: 1 }, b: null };
function nullable(k: string): string { const p = nul[k]; return String(p === undefined) + String(p === null) + String(p == null) + (p ? p.n : "-") + typeof p + String(nul[k] === undefined) + (p?.n ?? "d"); }
for (const k of ["a", "b", "zz"]) console.log(k, nullable(k));
function either(k: string): string { const m = (nul[k] || nul["a"]) as { n: number }; return String(m.n); }
for (const k of ["a", "b", "zz"]) console.log(k, either(k));
// Type parameter values
function mapValues<K extends PropertyKey, V, R>(obj: Record<K, V>, f: (v: V, k: K) => R): Record<K, R> {
  const keys = Object.keys(obj) as K[];
  return keys.reduce((acc, key) => { acc[key] = f(obj[key], key); return acc; }, {} as Record<K, R>);
}
console.log(JSON.stringify(mapValues({ a: undefined, b: 2, c: null } as Record<string, unknown>, (v) => String(v))));
console.log(JSON.stringify(mapValues({ a: 1, b: 2 }, (v) => v + 1)));
function group<T, Key extends string | number>(array: readonly T[], id: (item: T) => Key): Partial<Record<Key, T[]>> {
  return array.reduce((acc, item) => { const g = id(item); if (!acc[g]) acc[g] = []; acc[g].push(item); return acc; }, {} as Record<Key, T[]>);
}
console.log(JSON.stringify(group([1, 2, 3], (n) => (n % 2 ? "odd" : "even"))));
// Logical operators and ternaries
const fmts: Record<string, string> = { full: "F", e: "" };
interface P { name: string }
const ps: Record<string, P> = { a: { name: "A" } };
function or2(k: string, j: string): string | undefined { const f = fmts[k] || fmts[j]; return f; }
function orIs(k: string, j: string): boolean { const f = fmts[k] || fmts[j]; return f === undefined; }
function nc2(k: string, j: string): boolean { const f = fmts[k] ?? fmts[j]; return f === undefined; }
function orP(k: string, j: string): string { const p = ps[k] || ps[j]; return p.name; }
function orPT(k: string, j: string): string { const p = ps[k] || ps[j]; return p ? p.name : "none"; }
function ncP(k: string, j: string): string { const p = ps[k] ?? ps[j]; return p.name; }
function andP(k: string): string { const p = k !== "" && ps[k]; return p ? p.name : "none"; }
function tern(b: boolean, k: string): string { const p = b ? ps[k] : ps["a"]; return p.name; }
function ternU(b: boolean, k: string): boolean { const p = b ? ps[k] : ps["a"]; return p === undefined; }
function t(label: string, run: () => unknown): void { try { console.log(label, run()); } catch (e) { console.log(label, "threw", e instanceof TypeError); } }
for (const [k, j] of [["full", "zz"], ["zz", "full"], ["e", "zz"], ["zz", "yy"], ["e", "full"]] as [string, string][]) { t("or2", () => or2(k, j)); t("orIs", () => orIs(k, j)); t("nc2", () => nc2(k, j)); }
for (const [k, j] of [["a", "zz"], ["zz", "a"], ["zz", "yy"]] as [string, string][]) { t("orP", () => orP(k, j)); t("orPT", () => orPT(k, j)); t("ncP", () => ncP(k, j)); t("andP", () => andP(k)); t("tern", () => tern(true, k)); t("ternU", () => ternU(true, k)); }
// Calling a missing function held in a binding
type Fmt = (s: string) => string;
const table: Record<string, Fmt> = { p: (s) => s + "!" };
function callBound(k: string): string { const f = table[k]; return f(k); }
function callBang(k: string): string { const f = table[k]!; return f(k); }
for (const k of ["p", "zz"]) { t("callBound", () => callBound(k)); t("callBang", () => callBang(k)); }
// Callbacks
const esc: Record<string, string> = { "&": "&amp;" };
console.log("a&b<".replace(/[&<]/g, (m) => esc[m]));
console.log(JSON.stringify(["p", "zz"].map((k) => fmts[k])), ["a", "zz"].map((k) => ps[k]).length, ["full", "zz"].filter((k) => fmts[k]).length);
// Length through a present union
const un: Record<string, string[] | string> = { a: ["x", "y"], s: "abc" };
t("len", () => un["a"].length + un["s"].length); t("len0", () => un["zz"].length);
function firstOf<T>(m: Record<string, T[]>, k: string): T | undefined { const l = m[k]; return l ? l[0] : undefined; }
const nested: Record<string, Record<string, [number, string][]>> = { a: { x: [[1, "o"]] } };
function viaGeneric(k: string): string { return String(firstOf(nested[k], "x")); }
function wide(v: string | number): string { return typeof v === "string" ? v.toUpperCase() : "n"; }
const strs: Record<string, string> = { a: "q" };
for (const k of ["a", "zz"]) { t("viaGeneric", () => viaGeneric(k)); }
t("wide", () => wide(strs["a"]));
t("obj", () => Object.keys({ ...nested["zz"] }).length);
