// A union holding `PropertyKey | Partial<T>`, narrowed by `typeof` to a
// primitive, recovers the primitive from the arm that holds it; a
// `Partial<T>` arm holding a number (`Partial<number>`) answers by its value.
// No identity leaves the copy, so the function keeps `T`.

function keyOf<T>(items: T[], value: PropertyKey | Partial<T>): string {
  switch (typeof value) {
    case "string":
      return "string " + value.length + "/" + items.length;
    case "number":
      return "number " + (value + 1) + "/" + items.length;
    default:
      return typeof value + "/" + items.length;
  }
}

function forward<T>(items: T[], value: Partial<T>): string {
  return keyOf(items, value);
}

console.log(keyOf([{ a: 1 }], "ab"), keyOf([{ a: 1 }], 2), keyOf([{ a: 1 }], { a: 3 }));
console.log(forward([5], 5), forward(["s"], "xyz"), forward([{ a: 1 }], { a: 2 }));
