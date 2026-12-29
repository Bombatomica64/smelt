// A property defined without `enumerable: true` is read as any other and no enumeration lists it.
const u: any = { a: 1 };
Object.defineProperty(u, "h", { value: 3, writable: true, configurable: true });
console.log(
  u,
  u.h,
  "h" in u,
  Object.hasOwn(u, "h"),
  u.propertyIsEnumerable("h"),
  u.propertyIsEnumerable("a"),
);
console.log(
  Object.keys(u).join(),
  Object.values(u).join(),
  Object.entries(u).join(";"),
  JSON.stringify(u),
  JSON.stringify([u]),
);
console.log(Object.getOwnPropertyNames(u).join(), Reflect.ownKeys(u).join());
for (const k in u) console.log("in", k);
console.log({ ...u }, Object.assign({}, u), structuredClone(u));
u.h = 4;
console.log(u.h, Object.keys(u).join());
delete u.h;
u.h = 5;
console.log(Object.keys(u).join(), JSON.stringify(u));
Object.defineProperty(u, "a", { enumerable: false });
console.log(u.a, Object.keys(u).join(), JSON.stringify(u));
Object.defineProperty(u, "a", { enumerable: true, value: 9 });
console.log(u.a, Object.keys(u).join(), JSON.stringify(u));
export {};
