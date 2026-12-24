// New values under the keys of the object given: a dictionary, also where the
// values happen to have the type the object holds.
function mapValues<T extends object, K extends keyof T, V>(object: T, change: (value: T[K], key: K, object: T) => V): Record<K, V> {
  const result = {} as Record<K, V>;
  for (const key of Object.keys(object) as K[]) { result[key] = change(object[key], key, object); }
  return result;
}
const next = mapValues({ a: 1, b: 2, c: 3 }, (value) => ++value);
console.log(JSON.stringify(next), next.a + next.c, Object.keys(next).length);
const named = mapValues({ a: 1, b: 2 }, (value, key) => key + value);
console.log(JSON.stringify(named), named.b.length);
interface Point { x: number; y: number }
const point: Point = { x: 1, y: 2 };
const moved = mapValues(point, (value, key, whole) => { whole[key] = value * 10; return value + 1; });
console.log(JSON.stringify(moved), moved.x, JSON.stringify(point), moved === (point as unknown));

// The object's own values, in a `Record` over the keys asked for.
function chosen<T extends object, K extends keyof T>(object: T, keys: readonly K[]): Record<K, T[K]> {
  const result = {} as Record<K, T[K]>;
  for (const key of keys) { result[key] = object[key]; }
  return result;
}
const some: ("x" | "y")[] = ["x"];
const got = chosen({ x: 1, y: 2 }, some);
console.log(JSON.stringify(got), got.x, got.y === undefined, Object.keys(got).length);
