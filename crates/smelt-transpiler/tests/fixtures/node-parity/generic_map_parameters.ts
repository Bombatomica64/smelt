function sizeOf<K, V>(m: ReadonlyMap<K, V>): number { return m.size; }
function has<K, V>(m: ReadonlyMap<K, V>, k: K): boolean { return m.has(k); }
function look<K, V>(m: Map<K, V>, k: K, d: V): V { return m.get(k) ?? d; }
function keysOf<K, V>(m: Map<K, V>): K[] { return [...m.keys()]; }
function each<K, V>(m: Map<K, V>, f: (v: V, k: K) => void): void { m.forEach((v, k) => f(v, k)); }
function drop<K, V>(m: Map<K, V>, k: K): boolean { return m.delete(k); }
const m = new Map<string, number>([["a", 1], ["b", 2]]);
const o = { id: 1 };
const w = new Map<{ id: number }, string>();
w.set(o, "o"); console.log(sizeOf(m), sizeOf(w), has(m, "a"), has(w, o), look(m, "z", 9), look(w, o, "none"));
console.log(keysOf(m).join(), keysOf(w).length); each(m, (v, k) => console.log(k, v)); console.log(drop(m, "a"), m.size, drop(w, o), w.size);
class Registry<K, V> { held = new Map<K, V>(); put(k: K, v: V): this { this.held.set(k, v); return this; } }
class Named<K, V> extends Registry<K, V> { name = "r"; at(k: K): V | undefined { return this.held.get(k); } }
interface Holder<K> { counts: Map<K, number>; label: string }
function putTwice<K>(into: Registry<K, number>, k: K): number { into.put(k, 1).put(k, 2); return into.held.size; }
function bump<K>(holder: Holder<K>, k: K): number { const next = (holder.counts.get(k) ?? 0) + 1; holder.counts.set(k, next); return next; }
function bumpAll<K>(holder: Holder<K>, ks: K[]): number { let last = 0; for (const k of ks) last = bump(holder, k); return last; }
const named = new Named<string, number>();
console.log(putTwice(named, "x"), named.at("x"), named.at("y"), named.name);
const holder: Holder<number> = { counts: new Map(), label: "h" };
console.log(bump(holder, 7), bumpAll(holder, [7, 8, 7]), holder.counts.size, holder.label);
