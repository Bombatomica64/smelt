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
const remake = (value: unknown, ...args: unknown[]): unknown => {
  const Ctor = (value as object).constructor as new (...args: unknown[]) => unknown;
  return new Ctor(...args);
};
const listed = remake([1, 2], 7, 8) as number[];
console.log(JSON.stringify(listed), Array.isArray(listed), (remake([1], 3) as unknown[]).length);
console.log(remake(s, listed) === listed, JSON.stringify(remake(s)));
for (const length of [-1, 1.5, NaN]) {
  try { console.log(remake([1], length)); } catch (error) { console.log(String(error), error instanceof RangeError); }
}
