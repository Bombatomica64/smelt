// The text of a record read by a key that may be missing, for every kind of
// value, and the same reads made by destructuring patterns.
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
class Tag { t: string; constructor(t: string) { this.t = t; } toString(): string { return "tag:" + this.t; } }
class Plain { t: string; constructor(t: string) { this.t = t; } }
const nums: Record<string, number> = { big: 1e21, small: 1e-7, neg: -0, n: 5 };
const tags: Record<string, Tag> = { a: new Tag("x") };
const plains: Record<string, Plain> = { a: new Plain("x") };
const urls: Record<string, URL> = { a: new URL("https://e.com/x") };
const res: Record<string, RegExp> = { a: /q/g };
const sets: Record<string, Set<number>> = { a: new Set([1]) };
const lists: Record<string, number[]> = { a: [1, 2] };
const dates: Record<string, Date> = { a: new Date(0) };
const unions: Record<string, number | string> = { a: 1e21 };
function strs(k: string): void {
  attempt("num " + k, () => `${nums[k]}`);
  attempt("numadd " + k, () => "v" + nums[k]);
  attempt("numbound " + k, () => { const p = nums[k]; return "v" + p + `${p}` + String(p); });
  attempt("numjoin " + k, () => [nums[k]].join("-"));
  attempt("numts " + k, () => nums[k].toString());
  attempt("numfix " + k, () => nums[k].toFixed(1));
  attempt("tag " + k, () => `${tags[k]}` + String(tags[k]));
  attempt("tagadd " + k, () => "v" + tags[k]);
  attempt("plain " + k, () => `${plains[k]}`);
  attempt("url " + k, () => `${urls[k]}`);
  attempt("re " + k, () => `${res[k]}`);
  attempt("set " + k, () => `${sets[k]}`);
  attempt("list " + k, () => `${lists[k]}` + String(lists[k]));
  attempt("listadd " + k, () => "v" + lists[k]);
  attempt("date " + k, () => dates[k].getTime());
  attempt("union " + k, () => `${unions[k]}` + "v" + unions[k]);
}
for (const k of ["big", "small", "neg", "n", "a", "zz"]) strs(k);
function nested({ m: { [k2()]: p } }: { m: Record<string, Product> }): string { return p === undefined ? "none" : p.name; }
function k2(): string { return "zz"; }
function nestedDot({ m: { zz: p, a: q } }: { m: Record<string, Product> }): string { return (p === undefined ? "none" : p.name) + (q === undefined ? "none" : q.name); }
const t = { m: indexTyped(products) }; const e = { m: indexBy(products, (p) => p.sku) };
attempt("nested t", () => nested(t)); attempt("nested e", () => nested(e));
attempt("nestedDot t", () => nestedDot(t)); attempt("nestedDot e", () => nestedDot(e));
function viaConst(): string { const { m: { zz } } = e; return zz === undefined ? "none" : zz.name; }
attempt("viaConst", viaConst);
function declared({ sku, name }: Product): string { return sku + name; }
attempt("declared", () => declared(products[0]));
function dflt({ zz = products[1] }: Record<string, Product>): string { return zz.name; }
attempt("dflt", () => dflt(t.m));
function rest({ a, ...others }: Record<string, Product>): string { return (a === undefined ? "none" : a.name) + Object.keys(others).join(); }
attempt("rest", () => rest(t.m)); attempt("rest0", () => rest({}));
const arrow = ({ zz }: Record<string, number>): number => zz + 1;
attempt("arrow", () => arrow(nums));
attempt("keys", () => Object.keys(lists["zz"]).length);
attempt("values", () => Object.values(plains["zz"]).length);
attempt("entries", () => Object.entries(plains["a"]).length);
function show(): void {
const numbers: Record<string, number> = { bigints: 1e21, neg: -0, n: 5, inf: Infinity, nan: NaN };
const bigints: Record<string, bigint> = { n: 10n };
const words: Record<string, string> = { n: "s" };
const numberLists: Record<string, number[]> = { n: [1, -0] };
const numberRecords: Record<string, Record<string, number>> = { n: { x: 1, y: 2 } };
const flags: Record<string, boolean> = { n: true };
const mixed: Record<string, number | string> = { n: -0, bigints: 1e21 };
for (const k of ["big", "neg", "n", "inf", "nan", "zz"]) {
  const p = numbers[k];
  console.log(numbers[k], p, bigints[k], words[k], numberLists[k], numberRecords[k], flags[k]);
  console.log(mixed[k]);
  for (const x in numberRecords[k]) console.log("in", x);
  const q = numberRecords[k]; for (const x in q) console.log("in2", x);
  console.log(JSON.stringify({ a: numbers[k], b: numberLists[k], c: p }), JSON.stringify(numbers[k]), JSON.stringify([numbers[k]]));
}
}
show();
