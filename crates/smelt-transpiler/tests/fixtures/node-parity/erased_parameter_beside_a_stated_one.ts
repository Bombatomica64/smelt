// `Value` is lifted and `Obj` is erased: the record crosses erased, while the
// callback keeps the stated `Value`.
function findKey<Value, Obj extends { [key in string | number]: Value }>(
  object: Obj,
  predicate: (value: Value) => boolean,
): string | undefined {
  for (const key in object) {
    if (predicate(object[key] as Value)) {
      return key;
    }
  }
  return undefined;
}
console.log(findKey({ a: 1, b: 2 }, (v: number) => v === 2));
console.log(findKey({ a: "x" }, (v: string) => v === "y"));
