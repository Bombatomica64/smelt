// `typeof x === "object"` on a union with a type-parameter arm keeps that arm:
// an unconstrained `T` may be an array or a class instance, so the guard does
// not narrow the value to the union's record arm.
function isPlainObject<T>(data: Readonly<Record<PropertyKey, unknown>> | T): boolean {
  if (typeof data !== "object" || data === null) {
    return false;
  }
  const proto = Object.getPrototypeOf(data);
  return proto === null || proto === Object.prototype;
}
class Box {
  constructor(public v: number) {}
}
console.log(
  isPlainObject({ a: 1 }),
  isPlainObject([1, 2, 3]),
  isPlainObject(new Box(1)),
  isPlainObject("s"),
  isPlainObject(null),
  isPlainObject(Object.create(null)),
);
function describe<T>(value: { name: string } | T): string {
  switch (typeof value) {
    case "object":
      return Array.isArray(value) ? "array " + value.length : "object";
    default:
      return typeof value;
  }
}
console.log(describe({ name: "n" }), describe([1, 2]), describe(3), describe("x"));
