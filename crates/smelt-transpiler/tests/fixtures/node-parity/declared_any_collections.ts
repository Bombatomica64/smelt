// The declared element type of a new collection is the one it holds.
const a = new Set<any>([1, "x", null]);
console.log(a.size, [...a]);
const b: Set<any> = new Set([1, "x"]);
b.add(null); console.log(b.size, [...b]);
const c = new Map<string, any>([["a", 1], ["b", "two"], ["c", null]]);
c.set("d", [1]); console.log(c.size, [...c.values()]);
const d = new Set<unknown>(["x", 1]); d.add(true); console.log([...d]);
const e = new Set<number | string>([1]); e.add("x"); console.log([...e]);
const f = new Set<number | null>([1]); f.add(null); console.log([...f]);
function g(n: number): Set<any> | null { return n > 0 ? new Set<any>([1, "x", null]) : null; }
const h = g(1); if (h) { h.add("y"); console.log(h.size, [...h]); }
function i(n: number): Set<any> | number { if (n > 1) return new Set<any>([1, "x", null]); return n; }
const j = i(2); if (j instanceof Set) { j.add("y"); console.log(j.size, [...j]); }
function k(n: number): Set<any> | number { return n > 1 ? new Set([1]) : n; }
const l = k(2); if (l instanceof Set) { l.add("y"); console.log(l.size, [...l]); }
function m(n: number): Map<any, any> | number { return n > 1 ? new Map([["a", 1]]) : n; }
const o = m(2); if (o instanceof Map) { o.set(2, "y"); console.log(o.size, [...o]); }
for (const bad of [null, undefined, 5, {}] as any[]) { try { for (const x of bad) console.log(x); console.log("walked"); } catch (error) { console.log(error instanceof TypeError); } }
const t = new Set<any>([1, 2]); t.add("x"); console.log([...t]);
