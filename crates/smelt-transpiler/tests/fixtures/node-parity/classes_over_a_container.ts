class MapObject<K, V> {
  #held = new Map<K, V>();
  constructor(entries?: Iterable<readonly [K, V]> | null) {
    if (entries != null) for (const [key, value] of entries) this.set(key, value);
  }
  get size(): number { return this.#held.size; }
  get [Symbol.toStringTag](): string { return "Map"; }
  get(key: K): V | undefined { return this.#held.get(key); }
  set(key: K, value: V): this { this.#held.set(key, value); return this; }
  has(key: K): boolean { return this.#held.has(key); }
  delete(key: K): boolean { return this.#held.delete(key); }
  clear(): void { this.#held.clear(); }
  forEach(visit: (value: V, key: K, map: this) => void): void { this.#held.forEach((value, key) => { visit(value, key, this); }); }
  keys(): MapIterator<K> { return this.#held.keys(); }
  values(): MapIterator<V> { return this.#held.values(); }
  entries(): MapIterator<[K, V]> { return this.#held.entries(); }
  [Symbol.iterator](): MapIterator<[K, V]> { return this.entries(); }
}
class SetObject<T> {
  #held = new Set<T>();
  constructor(values?: Iterable<T> | null) {
    if (values != null) for (const value of values) this.add(value);
  }
  get size(): number { return this.#held.size; }
  get [Symbol.toStringTag](): string { return "Set"; }
  add(value: T): this { this.#held.add(value); return this; }
  has(value: T): boolean { return this.#held.has(value); }
  delete(value: T): boolean { return this.#held.delete(value); }
  clear(): void { this.#held.clear(); }
  forEach(visit: (value: T, key: T, set: this) => void): void { this.#held.forEach((value) => { visit(value, value, this); }); }
  keys(): SetIterator<T> { return this.#held.keys(); }
  values(): SetIterator<T> { return this.#held.values(); }
  entries(): SetIterator<[T, T]> { return this.#held.entries(); }
  [Symbol.iterator](): SetIterator<T> { return this.values(); }
}
class Counter extends MapObject<string, number> {
  bump(key: string): number { const next = (this.get(key) ?? 0) + 1; this.set(key, next); return next; }
}
class Tags extends SetObject<string> { note = "n"; override add(v: string): this { return super.add(v.toLowerCase()); } addAll(...xs: string[]): this { for (const x of xs) this.add(x); return this; } }
class Uniq<T> extends SetObject<T> { first(): T | undefined { for (const v of this) return v; return undefined; } }
const c = new Counter([["q", 3]]); c.bump("q"); c.bump("z");
console.log(c.size, [...c].join(";"), String(c), JSON.stringify(c), Object.keys(c).length);
const t = new Tags(["A", "b", "a"]).addAll("C"); console.log(t.size, [...t].join(), JSON.stringify(t), t.has("c"));
t.forEach((v, k, s) => console.log(v, k, s.size)); console.log([...t.entries()].join("|"), [...t.keys()].length);
const u = new Uniq<number>(new Set([5, 6])); console.log(u.first(), u.delete(5), u.first(), u.size); u.clear(); console.log(u.first(), u.size);
class Deep { id: number; constructor(id: number) { this.id = id; } } const dm = new MapObject<Deep, Tags>(); const k = new Deep(1); dm.set(k, t); console.log(dm.get(k) === t, dm.get(new Deep(1)));
