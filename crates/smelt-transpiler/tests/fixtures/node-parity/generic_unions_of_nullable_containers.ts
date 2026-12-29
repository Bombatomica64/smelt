// Collections held by unions a generic call answers, some of them untyped.
function pick<T>(v: Set<T> | T, d: T): Set<T> | T { return v; }
function pickMap<T>(v: Map<string, T> | T, d: T): Map<string, T> | T { return v; }
function pickList<T>(v: T[] | T, d: T): T[] | T { return v; }
function anySet(n: number): Set<any> | number | null { return n > 1 ? new Set<any>([1, "x", null]) : n > 0 ? 7 : null; }
function anyMap(n: number): Map<string, any> | number | undefined { return n > 1 ? new Map<string, any>([["a", 1]]) : n > 0 ? 7 : undefined; }
const a = pick<number | null>(new Set([1, null]), 5);
if (a instanceof Set) { a.add(9); a.delete(1); console.log(a.size, a.has(9), a.has(null), a.has(1)); for (const x of a) console.log(x); }
const b = pickMap<string | null>(new Map([["k", null]]), "z");
if (b instanceof Map) { b.set("l", "v"); console.log(b.size, b.get("k"), b.get("l"), b.get("m")); for (const [k, v] of b) console.log(k, v); b.clear(); }
console.log(b instanceof Map ? b.size : -1);
const c = pickList<number | undefined>([1, undefined], 5);
if (Array.isArray(c)) { c.push(undefined, 4); console.log(c.length, c[3], c.indexOf(4), c); }
const d = pick<any>(new Set<any>([1, "x"]), 5);
if (d instanceof Set) { d.add(null); console.log(d.size, d.has(null)); }
const e = anySet(2);
if (e instanceof Set) { e.add("y"); console.log(e.size, e.has("y"), [...e]); }
console.log(anySet(1), anySet(0));
const f = anyMap(2);
if (f instanceof Map) { f.set("b", null); console.log(f.size, f.get("b"), [...f.keys()]); }
console.log(anyMap(1), anyMap(0));
class Holder { held: Set<number | null> | number | null = null; map: Map<string, string | null> | string | null = null; }
const h = new Holder();
h.held = pick<number | null>(new Set<number | null>([null]), 1);
if (h.held instanceof Set) { h.held.add(2); console.log(h.held.size); }
h.map = pickMap<string | null>(new Map(), null);
if (h.map instanceof Map) { h.map.set("q", null); console.log(h.map.size, h.map.has("q")); }
const rec: Record<string, Set<number | null> | number | null> = { a: pick<number | null>(new Set([4]), 1), b: 3, c: null };
for (const k of Object.keys(rec)) { const v = rec[k]; if (v instanceof Set) { v.add(null); console.log(k, v.size); } else console.log(k, v); }
