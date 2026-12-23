// Every way a generic body reads a `T` that holds `null`: operators, containers,
// unions and records of it, and callbacks that take it.
const n: number | null = null;
const u: number | undefined = undefined;
function or<T>(v: T, o: T): T { return v ?? o; }
function either<T>(v: T, o: T): T { return v || o; }
function same<T>(a: T, b: T): boolean { return a === b; }
function pick<T>(v: T, d: T): T { return v === null ? d : v; }
function dflt<T>(v: T | undefined, d: T): T { return v === undefined ? d : v; }
function tpl<T>(v: T): string { return `${v}`; }
function add<T>(v: T): string { return "" + v; }
function sw<T>(v: T): string { switch (v) { case null: return "N"; case undefined: return "U"; default: return "D"; } }
function loose<T>(v: T): boolean { return v == null; }
function rec<T>(v: T, n: number): string { return n === 0 ? String(v) : rec(v, n - 1); }
function has<T>(xs: T[], v: T): boolean { return xs.includes(v); }
function at<T>(xs: T[], v: T): number { return xs.indexOf(v); }
function join<T>(xs: T[]): string { return xs.map((x) => String(x)).join("|"); }
function asRec<T>(v: T): string { const r = { v }; return JSON.stringify(r); }
function spread<T>(...xs: T[]): string { return JSON.stringify(xs); }
function mapd<T>(k: string, v: T): string { const m = new Map<string, T>(); m.set(k, v); return String(m.get(k)); }
function sets<T>(v: T): string { const s = new Set<T>(); s.add(v); return [...s].map((x) => typeof x).join(); }
function tup<T, U>(a: T, b: U): string { const t: [T, U] = [a, b]; return JSON.stringify(t); }
function dict<T>(v: T): string { const d: Record<string, T> = { a: v }; return JSON.stringify(d); }
type NU = number | null | undefined;
console.log(or<number | null>(n, 1), or<number | null>(n, n), either<number | null>(n, 2), either<number | null>(0, n));
console.log(same<NU>(null, undefined), same<number | null>(n, n), pick<number | null>(n, 4), dflt<number | null>(n, 4), dflt<number | null>(undefined, 4));
console.log(tpl(n), tpl(u), add(n), add(u), sw(n), sw(u), sw(1), loose(n), loose(u), rec(n, 2), rec(u, 2));
console.log(has<number | null>([1, n], n), at<number | null>([1, n], n), join<number | null>([1, n]), asRec(n), asRec(u), spread<number | null>(1, n));
console.log(mapd("k", n), sets(n), sets(u), tup(n, u), tup("a", n), dict(n));
function show<T>(value: T | string): string { return JSON.stringify([value]); }
function wrap<T>(value: T, name: string): (T | string)[] { return [value, name]; }
function deep<T>(value: T): string { const held: { inner: T; tag: string } = { inner: value, tag: "t" }; return JSON.stringify(held); }
console.log(show<number | null>(n), show<number | undefined>(u), wrap<number | null>(n, "a"), deep<number | null>(n), deep<number | undefined>(u));
function each<T>(items: T[], seen: (value: T) => string): string { let out = ""; for (const item of items) out += seen(item); return out; }
function own<T>(value: T, test: (value: T, other: T) => boolean): string { return test(value, value) + ":" + String(value); }
function pass<T>(items: T[]): string { return each(items, (value) => (value === null ? "null" : typeof value)); }
function mapped<T, U>(items: T[], f: (value: T) => U): string { return items.map(f).map((x) => String(x)).join(); }
const xs: (number | null)[] = [null, 1];
console.log(each(xs, (v) => String(v)), own<number | null>(null, (a, b) => a === b), pass(xs), mapped(xs, (v) => v));
function count<T>(xs: T[]): string { const s = new Set<T>(xs); return s.size + [...s].map((x) => String(x)).join(); }
function keyed<T>(xs: T[]): string { const m = new Map<T, number>(); for (const x of xs) m.set(x, (m.get(x) ?? 0) + 1); return m.size + [...m.keys()].map((x) => String(x)).join(); }
console.log(count<number | null | undefined>([null, undefined, 1, null]), keyed<number | null | undefined>([null, undefined, 1, null]), count<number | null>([null, 1, null]));
class TAbsence { note = "class"; }
function noted<T>(value: T): string { return typeof value + new TAbsence().note; }
function both<T, SmeltAbsenceT>(value: T, other: SmeltAbsenceT): string { return typeof value + typeof other; }
console.log(noted(n), both(n, n), both(n, u));
