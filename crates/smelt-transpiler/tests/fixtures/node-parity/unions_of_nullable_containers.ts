function given(n: number): Set<number | null> | number | null { return n > 1 ? new Set([1, null]) : n > 0 ? 4 : null; }
function givenMap(n: number): Map<string, number | undefined> | string { return n > 0 ? new Map([["a", undefined], ["b", 2]]) : "none"; }
function givenList(n: number): (string | null)[] | string | undefined { return n > 1 ? ["a", null] : n > 0 ? "text" : undefined; }
function givenAny(n: number): Set<any> | number { return n > 0 ? new Set([1, "x", null]) : 3; }
function pick<T>(v: Set<T> | T, d: T): Set<T> | T { return v ?? d; }
const a = given(2);
console.log(a instanceof Set ? a.size : a, given(1), given(0));
if (a instanceof Set) { a.add(9); console.log(a.size, a.has(9), a.has(null), [...a]); }
const b = givenMap(1);
if (b instanceof Map) { b.set("c", undefined); console.log(b.size, b.get("a"), b.has("c"), [...b.entries()]); }
const c = givenList(2);
if (Array.isArray(c)) { c.push(null); console.log(c.length, c, c.indexOf(null), c.map((x) => x ?? "-")); }
console.log(givenList(1), givenList(0), typeof givenMap(0), JSON.stringify([given(1), givenList(2)]));
const d = givenAny(1);
console.log(d instanceof Set ? d.size : d);
if (d instanceof Set) { d.add(9); console.log(d.size, d.has(null), d.has(9)); }
const e = pick<number | null>(new Set([1, null]), 5);
if (e instanceof Set) { e.add(7); console.log(e.size, e.has(7)); }
type Tree = number | null | (number | null)[] | { items: (Tree | undefined)[] };
function count(t: Tree | undefined): number { if (t === null || t === undefined) return 1; if (typeof t === "number") return 10; if (Array.isArray(t)) return t.reduce<number>((n, x) => n + (x === null ? 1 : 10), 0); return t.items.reduce<number>((n, x) => n + count(x), 0); }
console.log(count({ items: [1, null, undefined, [1, null], { items: [null] }] }));
const pairs: Record<string, [string, number | null] | string> = { x: ["a", null], y: "b" };
for (const key of Object.keys(pairs)) { const p = pairs[key]; console.log(typeof p === "string" ? p : `${p[0]} ${p[1]}`); }
const jobs: (((n: number) => number | null) | number)[] = [(n) => (n > 1 ? n : null), 3];
for (const j of jobs) console.log(typeof j === "function" ? [j(1), j(2)] : j);
