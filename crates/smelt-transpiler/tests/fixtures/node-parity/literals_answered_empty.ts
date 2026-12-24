// A literal whose callee answers an object of its type that lacks its keys.
export {};
function make<T extends object>(value: T): T {
  const Ctor = value.constructor as new () => T;
  return new Ctor();
}
function blank<T>(value: T): T { return new (value as any).constructor(); }
const s = { a: 1 };
const m = make(s);
console.log(m, JSON.stringify(m), Object.keys(m).length);
console.log(blank(s), s);
const e = make(s);
e.a = 4;
console.log(e, e.a + 1, s);
// The constructor of an array, and of an object given one.
const remake = (value: unknown, only: unknown): unknown => {
  const Ctor = (value as object).constructor as new (only: unknown) => unknown;
  return new Ctor(only);
};
const pair = (value: unknown, first: unknown, second: unknown): unknown => {
  const Ctor = (value as object).constructor as new (first: unknown, second: unknown) => unknown;
  return new Ctor(first, second);
};
const listed = pair([1, 2], 7, 8);
console.log(JSON.stringify(listed), Array.isArray(listed), (remake([1], 3) as unknown[]).length, JSON.stringify(remake([1], "3")));
console.log(remake(s, listed) === listed, JSON.stringify(remake(s, undefined)));
for (const length of [-1, 1.5, NaN]) {
  try { console.log(remake([1], length)); } catch (error) { console.log(String(error), error instanceof RangeError); }
}
