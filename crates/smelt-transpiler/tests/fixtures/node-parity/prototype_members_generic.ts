declare global {
  interface Map<K, V> { mapValues<U>(f: (v: V, k: K) => U): Map<K, U>; keyed(): K[]; twice<U>(f: (v: V) => U): U[]; pick(k: K): V | undefined }
  interface Array<T> { groupTo<K>(f: (x: T) => K): Map<K, T[]>; both<U>(o: U[]): [T, U][]; empty(): T[] }
  interface Set<T> { plus(o: Set<T>): Set<T> }
}
Map.prototype.mapValues = function <K, V, U>(this: Map<K, V>, f: (v: V, k: K) => U) { const m = new Map<K, U>(); for (const [k, v] of this) m.set(k, f(v, k)); return m; };
Map.prototype.keyed = function () { return [...this.keys()]; };
Map.prototype.twice = function (f) { return [...this.mapValues(f).values(), ...this.mapValues(f).values()]; };
Map.prototype.pick = function (k) { return this.get(k); };
Array.prototype.groupTo = function (f) { const m = new Map(); for (const x of this) { const k = f(x); m.set(k, [...(m.get(k) ?? []), x]); } return m; };
Array.prototype.both = function (o) { return this.map((x, i) => [x, o[i]]); };
Array.prototype.empty = function () { return []; };
Set.prototype.plus = function (o) { return new Set([...this, ...o]); };
const m = new Map([["a", 1], ["b", 2]]);
console.log(m.mapValues((v) => v + 1), m.mapValues((v, k) => k + v).keyed(), m.twice((v) => `${v}`), m.pick("b"));
console.log([1, 2, 3].groupTo((x) => x % 2), ["x", "y"].both([1, 2]), [1].empty().length, new Set([1]).plus(new Set([2])));
const e = new Map<string, number[]>().mapValues((v) => v.length);
e.set("q", 3);
console.log(e, ([] as string[]).groupTo((s) => s.length).size);
export {};
