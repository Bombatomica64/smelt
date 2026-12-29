// The keys of a generic value that a type guard found to be an object.
function isObject(value: any): value is object {
  return value !== null && (typeof value === "object" || typeof value === "function");
}
function lastKey<T>(held: T | null | undefined, accepts: (value: T[keyof T], key: string) => boolean): string | undefined {
  if (!isObject(held)) return undefined;
  const keys = Object.keys(held);
  return keys.findLast((key) => accepts(held[key as keyof T], key));
}
console.log(lastKey({ a: 1, b: 2, c: 3 }, (value) => value < 3));
console.log(lastKey(null as { a: number } | null, () => true), lastKey(undefined, () => true));
console.log(lastKey(["x", "y"], (value, key) => key === "0"), lastKey(4, () => true));
// The same with a callback of anything: nothing else asks for the type of `held`.
function lastKeyOfAny<T>(held: T | null | undefined, accepts: (value: any, key: string, whole: any) => boolean): string | undefined {
  if (!isObject(held)) return undefined;
  const keys = Object.keys(held);
  return keys.findLast((key) => accepts(held[key as keyof T], key, held));
}
console.log(lastKeyOfAny({ a: 1, b: 2, c: 3 }, (value, _key, whole) => value < whole.c));
console.log(lastKeyOfAny(null as { a: number } | null, () => true), lastKeyOfAny(["x", "y"], (value) => value === "x"));
