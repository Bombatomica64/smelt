// `object` holds what is no primitive, and `Object` holds a primitive too.
function count(o: object): number {
  return Object.keys(o).length;
}
console.log(
  count({ a: 1 }),
  count([1, 2]),
  count(() => 1),
  count(new Date(0)),
);
const w = new WeakMap<object, number>();
const k = { a: 1 };
w.set(k, 5);
console.log(w.get(k), w.has({}));
let any: object = k;
console.log(any === k, any);
any = [3];
console.log(any);
function isObject(v: {}): v is object {
  return typeof v === "object" || typeof v === "function";
}
console.log([1, "s", {}, [], () => 1].map((v) => isObject(v)).join());
type NonPrim<T> = T extends object ? "o" : "p";
const np: NonPrim<number> = "p";
console.log(np);
const boxed: Object[] = [1, "x", { a: 1 }];
console.log(boxed.length, boxed);
function obj(o: Object): string {
  return o.toString();
}
console.log(obj(12), obj("t"), obj([1, 2]), obj(true));
class P {
  toString(): string {
    return "P!";
  }
}
console.log(obj(new P()), `${new P() as {}}`, String(new P() as Object));
