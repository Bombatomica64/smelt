// A key that is a symbol, or any property key, names the property a descriptor defines.
const s = Symbol("s");
const o: any = { a: 1 };
Object.defineProperty(o, s, { value: 1, enumerable: false });
console.log(Object.getOwnPropertySymbols(o).length, o[s], o.propertyIsEnumerable(s));
console.log(Object.getOwnPropertySymbols({ ...o }).length, Object.keys(o).join());
function define(target: object, key: PropertyKey, value: unknown) {
  return Object.defineProperty(target, key, { value, enumerable: true });
}
console.log(define({}, "k", 1), define({}, 7, 2));
for (const key of ["x", s]) console.log(Reflect.ownKeys(define({}, key, 1)).length);
export {};
