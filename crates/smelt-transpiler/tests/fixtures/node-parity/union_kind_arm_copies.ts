// A kind test or `typeof` on a union whose arms that mention `T` are the bare
// `T`, a mapped `Partial<T>`, or arms whose kind their type fixes (`T[]`, a
// callback) reads the `T` arm from an erased copy of the value it holds, so
// the function keeps `T`.

function kindOf<T>(items: T[], value: T | T[]): string {
  if (Array.isArray(value)) return "array " + value.length + "/" + items.length;
  return typeof value + "/" + items.length;
}

function shapeOf<T>(items: T[], value: Partial<T> | string): string {
  if (typeof value === "string") return "key/" + items.length;
  return (Array.isArray(value) ? "array" : typeof value) + "/" + items.length;
}

// The narrowed object arm is the caller's object itself.
function objectOrNull<T>(items: T[], value: PropertyKey | Partial<T>): Partial<T> | null {
  switch (typeof value) {
    case "object":
      return items.length >= 0 ? value : null;
    default:
      return null;
  }
}

// Negative: the guard is a kind test, but the narrowed list is then written
// through an erased alias, which an erased copy would lose.
function appendLoose<T>(items: T[], value: T | T[]): number {
  if (Array.isArray(value)) {
    const loose: unknown[] = value;
    loose.push("x");
    return value.length + items.length;
  }
  return items.length;
}

const loose: any = JSON.parse("[1,2]");
const o = { a: 1 };
console.log(kindOf([1], 3), kindOf([1], [1, 2]), kindOf(["a"], "s"), kindOf([1], loose));
console.log(shapeOf([{ a: 1 }], { a: 1 }), shapeOf([{ a: 1 }], "k"), shapeOf([[1]], [1]), shapeOf([1], loose));
console.log(objectOrNull([o], o) === o, objectOrNull([o], "a"));
console.log(appendLoose([1], [1, 2]), appendLoose([1], 3));
