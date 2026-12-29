function isObject(value?: unknown): value is object {
  return value !== null && (typeof value === "object" || typeof value === "function");
}
function identity<T>(value: T): T { return value; }
function makeIteratee(by?: any): (...args: any[]) => any {
  return typeof by === "function" ? by : typeof by === "string" ? (value: any) => value[by] : (value: any) => value === by;
}
function findLastKey<T>(obj: T | null | undefined, predicate?: any): string | undefined {
  if (!isObject(obj)) return undefined;
  const iteratee = makeIteratee(predicate ?? identity);
  const keys = Object.keys(obj);
  return keys.findLast(key => iteratee(obj[key as keyof T], key, obj));
}
function lastOfNull<T>(obj: T | null, predicate?: any): string | undefined {
  if (!isObject(obj)) return undefined;
  const iteratee = makeIteratee(predicate ?? identity);
  return Object.keys(obj).findLast(key => iteratee(obj[key as keyof T], key, obj));
}
function lastOfValue<T>(obj: T, predicate?: any): string | undefined {
  if (!isObject(obj)) return undefined;
  const iteratee = makeIteratee(predicate ?? identity);
  return Object.keys(obj as any).findLast(key => iteratee((obj as any)[key], key, obj));
}
const people = { a: { age: 1, on: true }, b: { age: 2, on: true }, c: { age: 1, on: false } };
console.log(findLastKey(people, (p: any) => p.age === 1), findLastKey(people, "on"), findLastKey(people));
console.log(findLastKey(null), findLastKey(undefined, "on"), findLastKey(3 as any), findLastKey({ x: 0, y: 5, z: 0 }));
console.log(lastOfNull(people, "on"), lastOfNull(null), lastOfValue(people, "on"), lastOfValue([0, 7, 0]));

function isPlain(value: unknown): value is Record<PropertyKey, any> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}
function keysOf<T>(obj: T): string[] { return isPlain(obj) ? Object.keys(obj as Record<PropertyKey, any>) : []; }
function upper<T>(obj: T): any {
  if (Array.isArray(obj)) return obj.map(item => upper(item));
  if (isPlain(obj)) {
    const result = {} as any;
    const keys = Object.keys(obj as Record<PropertyKey, any>);
    for (const key of keys) result[key.toUpperCase()] = upper((obj as Record<PropertyKey, any>)[key]);
    return result;
  }
  return obj;
}
function sizeOf<T>(obj: T): number { return Object.values(obj as Record<string, unknown>).length + Object.entries(obj as any).length; }
console.log(JSON.stringify(upper({ a: 1, b: { c: [2, { d: 3 }] } })), upper(4), JSON.stringify(upper([{ x: 1 }])));
console.log(keysOf({ p: 1, q: 2 }), keysOf([1]), sizeOf({ p: 1 }), sizeOf(["a", "b"]));

function zipAll<T>(...arrs: Array<readonly T[]>): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < arrs[0].length; i++) out.push(arrs.map((a) => a[i]));
  return out;
}
function zipSome<T>(a: ArrayLike<T>): Array<[T | undefined]>;
function zipSome<T>(...arrays: Array<ArrayLike<T> | null | undefined>): Array<Array<T | undefined>>;
function zipSome<T>(...arrays: Array<ArrayLike<any> | null | undefined>): Array<Array<T | undefined>> {
  if (!arrays.length) return [];
  return zipAll(...(arrays.filter((group) => Array.isArray(group)) as any[][]));
}
console.log(zipSome([1, 2], [3, 4]), zipSome(["a"], null, ["b"]), zipSome());
