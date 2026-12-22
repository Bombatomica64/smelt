// A record passed to an erased generic's `Partial<T> | string` parameter is
// the `T` value the mapped arm holds: it goes into that arm, as it would into
// a bare `T` arm. `keyCount` writes its list through an `unknown[]` alias, so
// it stays erased, and the call site builds its union.

function keyCount<T>(items: T[], value: Partial<T> | string): string {
  const loose: unknown[] = items;
  loose.push(value);
  if (typeof value === "string") {
    return "key " + value + "/" + items.length;
  }
  return "keys " + Object.keys(value).length + "/" + items.length;
}

console.log(keyCount([{ a: 1, b: 2 }], { a: 1 }), keyCount([{ a: 1 }], "a"));
console.log(keyCount([{ a: 1, b: 2 }], { a: 3, b: 4 }));
