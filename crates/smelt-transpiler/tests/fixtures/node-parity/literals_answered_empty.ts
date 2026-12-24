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
