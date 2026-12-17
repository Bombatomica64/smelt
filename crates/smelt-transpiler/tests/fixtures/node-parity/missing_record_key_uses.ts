// What a program does with a record read by a key that may be missing: writes
// through it, arithmetic, calls, iteration, spreads, loops, class fields, `try`.
// Keys a type declares, arrays and strings are read as before.
interface Product { sku: string; name: string; price: number }
const products: Product[] = [{ sku: "a", name: "Apple", price: 3 }, { sku: "b", name: "Bun", price: 0 }];
type Bounded<T> = T extends Record<infer K, unknown> ? (string extends K ? T : Partial<T>) : never;
function dispatch(impl: (...args: any) => unknown, args: readonly unknown[]): unknown {
  return impl(...args);
}
function indexBy<T, K extends PropertyKey>(data: readonly T[], fn: (t: T) => K): Bounded<Record<K, T>>;
function indexBy(...args: readonly unknown[]): unknown {
  return dispatch(indexImpl, args);
}
function indexImpl<T, K extends PropertyKey>(data: readonly T[], fn: (t: T) => K): Bounded<Record<K, T>> {
  const out: Partial<Record<K, T>> = {};
  for (const item of data) out[fn(item)] = item;
  return out as Bounded<Record<K, T>>;
}
function indexTyped(items: readonly Product[]): Record<string, Product> {
  const out: Record<string, Product> = {};
  for (const item of items) out[item.sku] = item;
  return out;
}
function attempt(label: string, run: () => unknown): void {
  try { console.log(label, run()); } catch (e) { console.log(label, "threw", e instanceof TypeError); }
}
type Fixed = Record<"a" | "b", number>;
interface Shape { a: string; n?: number }
const counts: Record<string, number> = { a: 1 };
const lists: Record<string, number[]> = { a: [1, 2] };
const nested: Record<string, Record<string, number>> = { a: { x: 1 } };
const fns: Record<string, (n: number) => number> = { a: (n) => n + 1 };
const moduleRead = counts["missing"];
class Holder { items: Record<string, Product> = {}; get(k: string): string { const p = this.items[k]; return p ? p.name : "none"; } name(k: string): string { return this.items[k].name; } }
const holder = new Holder(); holder.items["a"] = products[0];
function inc(k: string): string { const c: Record<string, number> = { a: 1 }; c[k] += 1; c[k]++; return String(c[k]); }
function orInc(k: string): number { const c: Record<string, number> = { a: 1 }; c[k] = (c[k] ?? 0) + 1; return c[k]; }
function orInc2(k: string): number { const c: Record<string, number> = { a: 1 }; c[k] = (c[k] || 0) + 1; return c[k]; }
function arith(k: string): number { return counts[k] * 2; }
function pushTo(k: string): number { const own: Record<string, number[]> = { a: [1, 2] }; own[k].push(9); return own[k].length; }
function guardPush(k: string): number { const g: Record<string, number[]> = {}; if (!g[k]) g[k] = []; g[k].push(3); g[k].push(4); return g[k].length; }
function nullishAssign(k: string): number { const g: Record<string, number[]> = {}; (g[k] ??= []).push(3); return g[k].length; }
function nest(k: string): number { return nested[k].x; }
function nestWrite(k: string): number { const m: Record<string, Record<string, number>> = { a: {} }; m[k].z = 5; return m["a"].z; }
function callIt(k: string): number { return fns[k](1); }
function spread(k: string): number { return [...lists[k], 1].length; }
function spreadMax(k: string): number { return Math.max(...lists[k]); }
function objSpread(k: string): string { return JSON.stringify({ ...nested[k], y: 2 }); }
function iterate(k: string): number { let t = 0; for (const n of lists[k]) t += n; return t; }
function fixed(): number { const f: Fixed = { a: 1, b: 2 }; return f.a + f["b"]; }
function fixedKey(k: "a" | "b"): number { const f: Fixed = { a: 1, b: 2 }; const v = f[k]; return v + 1; }
function letOther(k: string): string { let p = products[0]; p = indexTyped(products)[k]; return p.name; }
function letNum(k: string): number { let n = 0; n = counts[k]; return n + 1; }
function annotated(k: string): string { const n: number = counts[k]; return typeof n; }
function annotatedP(k: string): boolean { const p: Product = indexTyped(products)[k]; return p === undefined; }
function asserted(k: string): string { const p = indexTyped(products)[k] as Product; return p === undefined ? "none" : p.name; }
function optRec(k: string, r?: Record<string, Product>): string { return r?.[k]?.name ?? "none"; }
function method(k: string): string { const r: Record<string, string> = { a: "x" }; return r[k].toUpperCase(); }
function arr(i: number): boolean { const xs = [1, 2]; const x = xs[i]; return x === 1; }
function str(i: number): boolean { const x = "ab"[i]; return x === "a"; }
function keysLoop(): number { let t = 0; for (const k of Object.keys(counts)) t += counts[k]; return t; }
function mapped(): string { return Object.keys(counts).map((k) => counts[k]).join(","); }
function writeField(k: string): number { const r = indexTyped([{ sku: "a", name: "q", price: 1 }]); r[k].price = 7; return r["a"].price; }
function cmpNum(k: string): string { return counts[k] > 0 ? "pos" : "no"; }
function tern(k: string): string { const n = counts[k]; return n === undefined ? "u" : n.toFixed(1); }
function sw(k: string): string { switch (counts[k]) { case 1: return "one"; case undefined: return "undef"; default: return "other"; } }
function shape(s: Shape): string { const { a, n } = s; return a + String(n); }
function destr2(k: string): number { const { [k]: n = 7 } = counts; return n; }
function inArray(k: string): number { const xs = [counts[k], 5]; return xs.length; }
function objLit(k: string): string { return JSON.stringify({ n: counts[k] }); }
function tpl(k: string): string { return `${counts[k]}|` + counts[k]; }
function eqPrim(k: string): boolean { return counts[k] === 1; }
function eqTwo(k: string): boolean { return counts[k] === counts["nope"]; }
console.log(moduleRead, moduleRead === undefined);
for (const k of ["a", "zz"]) {
  attempt("inc " + k, () => inc(k));
  attempt("orInc " + k, () => orInc(k));
  attempt("orInc2 " + k, () => orInc2(k));
  attempt("arith " + k, () => arith(k));
  attempt("pushTo " + k, () => pushTo(k));
  attempt("guardPush " + k, () => guardPush(k));
  attempt("nullishAssign " + k, () => nullishAssign(k));
  attempt("nest " + k, () => nest(k));
  attempt("nestWrite " + k, () => nestWrite(k));
  attempt("callIt " + k, () => callIt(k));
  attempt("spread " + k, () => spread(k));
  attempt("spreadMax " + k, () => spreadMax(k));
  attempt("objSpread " + k, () => objSpread(k));
  attempt("iterate " + k, () => iterate(k));
  attempt("letOther " + k, () => letOther(k));
  attempt("letNum " + k, () => letNum(k));
  attempt("annotated " + k, () => annotated(k));
  attempt("annotatedP " + k, () => annotatedP(k));
  attempt("asserted " + k, () => asserted(k));
  attempt("method " + k, () => method(k));
  attempt("writeField " + k, () => writeField(k));
  attempt("cmpNum " + k, () => cmpNum(k));
  attempt("tern " + k, () => tern(k));
  attempt("sw " + k, () => sw(k));
  attempt("destr2 " + k, () => destr2(k));
  attempt("inArray " + k, () => inArray(k));
  attempt("objLit " + k, () => objLit(k));
  attempt("tpl " + k, () => tpl(k));
  attempt("eqPrim " + k, () => eqPrim(k));
  attempt("eqTwo " + k, () => eqTwo(k));
  attempt("optRec " + k, () => optRec(k, indexTyped(products)) + optRec(k));
  attempt("holder " + k, () => holder.get(k)); attempt("holderName " + k, () => holder.name(k));
}
attempt("fixed", () => fixed()); attempt("fixedKey", () => fixedKey("b")); attempt("arr", () => arr(0)); attempt("str", () => str(0));
attempt("keysLoop", () => keysLoop()); attempt("mapped", () => mapped()); attempt("shape", () => shape({ a: "s" }));
function same(k: string): string {
  const r = indexBy(products, (p) => p.sku);
  try { const p = r[k]; return p.name; } catch (e) { return "caught"; }
}
function bang(k: string): string {
  const r = indexTyped(products);
  try { const p = r[k]!; return p.name; } catch (e) { return "caught"; }
}
attempt("same a", () => same("a")); attempt("same m", () => same("m"));
attempt("bang a", () => bang("a")); attempt("bang m", () => bang("m"));
