// `WeakMap` and `WeakSet` keep their entries by object identity and answer
// `set`/`get`/`has`/`delete` (`add` for a set) as JavaScript does; they are
// not instances of `Map`/`Set`. Every method threw "value is not a function".
class Node2 {
  constructor(public v: number) {}
}
function isMapLike(value: unknown): boolean {
  return value instanceof Map;
}
// A per-object cache (Hono's `basePath`): an empty `[]` fallback in a
// `Record<number, string>` slot is that empty record.
const cacheMap: WeakMap<Node2, Record<number, string>> = new WeakMap();
function cached(owner: Node2, index: number): string {
  const cache = cacheMap.get(owner) || [];
  if (typeof cache[index] === "string") {
    return cache[index] + " (cached)";
  }
  const result = `v${owner.v}:${index}`;
  cache[index] = result;
  cacheMap.set(owner, cache);
  return result;
}
function main(): void {
  const cache = new WeakMap<object, string>();
  const k1 = { id: 1 };
  const k2 = { id: 1 };
  cache.set(k1, "one").set(k2, "two");
  console.log(cache.get(k1), cache.get(k2), cache.has(k1), cache.has({ id: 1 }));
  console.log(cache.delete(k1), cache.has(k1), cache.get(k1), cache.delete(k1));
  const seen = new WeakSet<object>();
  seen.add(k1).add(k1);
  console.log(seen.has(k1), seen.has(k2), seen.delete(k1), seen.has(k1));
  const m: unknown = cache;
  console.log(m instanceof Map, m instanceof WeakMap, isMapLike(cache), isMapLike(new Map()));
  console.log(Object.prototype.toString.call(cache), Object.prototype.toString.call(seen));
  const meta = new WeakMap<Node2, number>();
  const n = new Node2(3);
  meta.set(n, 9);
  console.log(meta.get(n), meta.get(new Node2(3)), meta.has(n));
  console.log(cached(n, 0), cached(n, 0), cached(n, 1), cached(new Node2(3), 0));
}

main();
