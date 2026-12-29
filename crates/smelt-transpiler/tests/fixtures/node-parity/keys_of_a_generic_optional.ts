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
// An optional read of it gives the member as an erased value.
function lastRead<T>(held: T | null | undefined, keys: string[], accepts: (value: any, key: string) => boolean): string | undefined {
  return keys.findLast((key) => accepts(held?.[key as keyof T], key));
}
console.log(lastRead({ a: 1, b: 2, c: 3 }, ["a", "b", "c"], (value) => value < 3), lastRead(null, ["a"], (value) => value === undefined));
console.log(lastRead(["x", "y"], ["0", "1", "2"], (value) => value === "x"), lastRead(undefined as string | undefined, ["0"], () => false));
