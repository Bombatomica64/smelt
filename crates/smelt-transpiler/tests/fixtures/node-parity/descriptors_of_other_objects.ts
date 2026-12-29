// Lists, functions and strings: their own descriptors, and properties defined on them.
const xs = [1, 2];
Object.defineProperty(xs, "tag", { value: "t", enumerable: true });
console.log(
  (xs as any).tag,
  Object.keys(xs).join(),
  Object.getOwnPropertyDescriptor(xs, "length"),
  Object.getOwnPropertyDescriptor(xs, 0),
);
const ys: any = [1];
Object.defineProperty(ys, "raw", { value: ["x"] });
console.log(
  ys.raw,
  Object.keys(ys).join(),
  Object.getOwnPropertyNames(ys).join(),
  JSON.stringify(ys),
);
function named(a: number) {
  return a;
}
Object.defineProperty(named, "name", { value: "other" });
Object.defineProperty(named, "extra", { value: 1 });
console.log(named.name, (named as any).extra, Object.keys(named).length, named.length);
console.log(
  Object.getOwnPropertyDescriptor("ab", "length"),
  Object.getOwnPropertyDescriptor("ab", 1),
);
const def = Reflect.defineProperty;
const get = Object.getOwnPropertyDescriptor;
const o = {};
console.log(def(o, "q", { value: 1 }), get(o, "q"));
export {};
