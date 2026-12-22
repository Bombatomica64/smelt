// A generic body may hold values the erased carrier carries for their own
// sake: the answer of a callback typed `=> unknown`, a value typed `any`. When
// none of the values a statement touches mentions the function's type
// parameter, the statement renders the same whether the function is generic
// or erased, so its use of the carrier does not keep `T` erased.

// The callback's `unknown` answer is only tested for truthiness.
function countTruthy<T>(items: readonly T[], test: (item: T) => unknown): number {
  let count = 0;
  for (const item of items) {
    const verdict = test(item);
    if (verdict) count += 1;
  }
  return count;
}

// The `unknown` answer is asked its kind and serialized.
function describeAll<T>(items: readonly T[], label: (item: T) => unknown): string[] {
  const out: string[] = [];
  for (const item of items) {
    const raw = label(item);
    const text = typeof raw === "string" ? raw : JSON.stringify(raw);
    out.push(text);
  }
  return out;
}

// An `any` walked by key, handed back as the default's type.
function lookup<TDefault>(value: unknown, path: string, fallback: TDefault): TDefault {
  let current: any = value;
  for (const key of path.split(".")) {
    if (current === null || current === undefined) return fallback;
    current = current[key];
  }
  return current === undefined ? fallback : current;
}

// Still erased: the list of `T` itself is handed to the carrier, and the
// write through that alias must show in the list (an erased copy of a
// generic list would not see it).
function pushMarker<T>(items: T[]): number {
  const loose: unknown[] = items;
  loose.push("marker");
  return items.length;
}

console.log(countTruthy([1, 0, 2, 3], (n) => n % 2), countTruthy(["a", "", "b"], (s) => s));
console.log(describeAll([1, 2], (n) => (n > 1 ? "big" : { n })).join("|"));
console.log(lookup({ a: { b: 2 } }, "a.b", 0), lookup({ a: { b: "x" } }, "a.c", "none"), lookup(null, "a", 7));
console.log(pushMarker([1, 2, 3]), pushMarker(["a"]));
