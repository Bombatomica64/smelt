// What a union holds after its tests failed is whatever is left, not the arm TypeScript names.
type Named = { toString(): string };
function kind(path: PropertyKey | readonly PropertyKey[] | Named): string {
  switch (typeof path) {
    case "string":
      return `string ${path}`;
    case "number":
    case "symbol":
      return Object.is(path, -0) ? "minus zero" : "key";
    default: {
      if (Array.isArray(path)) {
        return `list ${path.length}`;
      }
      return Object.is(path?.valueOf(), -0) ? "never" : `rest ${String(path)}`;
    }
  }
}
function key(path: PropertyKey | readonly PropertyKey[]): string {
  switch (typeof path) {
    case "string":
      return `string ${path}`;
    case "number":
    case "symbol":
      return Object.is(path, -0) ? "minus zero" : "key";
    default:
      if (Array.isArray(path)) {
        return `list ${path.length} ${path.join()}`;
      }
      if (Object.is(path?.valueOf(), -0)) {
        return "never";
      }
      path = String(path);
      return `text ${path}`;
  }
}
console.log(key("a"), key(-0), key(0), key(Symbol("s")), key(["a", 1]), key([]));
console.log(key(null as any), key(undefined as any));
console.log(kind("a"), kind(-0), kind(["a", 1]), kind({ toString: () => "own" }));
