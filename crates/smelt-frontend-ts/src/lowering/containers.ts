export class SmeltMapObject<K, V> {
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
export class SmeltSetObject<T> {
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
