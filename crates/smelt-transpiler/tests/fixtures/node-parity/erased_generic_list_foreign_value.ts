// A documented Smelt divergence, not Node parity. A generic callee that keeps
// its type parameter erased writes a string into the caller's `number[]`
// through an `unknown[]` alias, which TypeScript accepts. Node keeps the
// string in the array. Smelt's typed list holds numbers, so the erased side
// keeps the string and the typed side's next use throws a TypeError naming
// both kinds, as a union arm the static type excludes does.

function smuggle<T>(items: T[]): number {
  const loose: unknown[] = items;
  loose.push("text");
  return items.length;
}

function lengthOf(items: number[]): number {
  return items.length;
}

const mixed = [1, 2];
console.log("erased side", smuggle(mixed));
try {
  console.log("typed side", lengthOf(mixed));
} catch (error) {
  console.log("typed side threw", error instanceof TypeError, (error as Error).message);
}
