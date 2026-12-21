// Mapped types over a type parameter (`Partial<T>`, `Readonly<T>`,
// `Required<T>`, `Pick<T, K>` with `K` free) are kept apart from `T` itself,
// and every value of one is stored, written, bound and returned as `T`'s.

// A keyed write into a `Partial<Pick<T, K>>` local (remeda's `pick`).
function pickKeys<T extends object, K extends keyof T>(source: T, keys: readonly K[]): Partial<Pick<T, K>> {
  const out: Partial<Pick<T, K>> = {};
  for (const key of keys) {
    if (key in source) {
      out[key] = source[key];
    }
  }
  return out;
}

// A `Pick<T, K>` accumulator threaded through `reduce` (radash's `pick`); the
// call binds `T` through the mapped return type.
function pickReduce<T extends object, K extends keyof T>(source: T, keys: K[]): Pick<T, K> {
  return keys.reduce((acc, key) => {
    if (Object.prototype.hasOwnProperty.call(source, key)) acc[key] = source[key];
    return acc;
  }, {} as Pick<T, K>);
}

// A rest parameter whose type is a parameter bounded by `Partial<T>` with
// `T extends unknown[]`: an array (radash's `partial`).
function partialApply<T extends unknown[], A extends Partial<T>, R>(
  fn: (...args: T) => R,
  ...given: A
): (...rest: unknown[]) => R {
  return (...rest: unknown[]) => fn(...([...given, ...rest] as unknown as T));
}

// Arms that differ only by a mapped type over the same parameter.
type MaybePartial<T, Loose extends boolean> = Loose extends true ? Partial<T> : T;
function loosen<T>(value: T): MaybePartial<T, true> {
  return value;
}

// `Readonly<T>` and `Required<T>` values read back as `T`'s.
function frozenName<T extends { name?: string }>(value: Readonly<T>): string {
  return value.name ?? "anonymous";
}
function requiredName<T extends { name?: string }>(value: Required<T>): string {
  return String(value.name);
}

// The lodash-style predicate union (es-toolkit's `dropRightWhile`): every
// `typeof` branch, a `??` default, and a `Partial<T>` arm read at run time.
function identity<T>(value: T): T {
  return value;
}
function countMatching<T>(
  items: readonly T[],
  predicate?: ((item: T, index: number) => unknown) | Partial<T> | [keyof T, unknown] | PropertyKey,
): number {
  const chosen = predicate ?? identity;
  let count = 0;
  items.forEach((item, index) => {
    switch (typeof chosen) {
      case "function":
        if (chosen(item, index)) count += 1;
        break;
      case "object":
        if (Array.isArray(chosen)) {
          if ((item as any)[chosen[0]] === chosen[1]) count += 1;
        } else if (Object.entries(chosen as object).every(([key, value]) => (item as any)[key] === value)) {
          count += 1;
        }
        break;
      default:
        if ((item as any)[chosen as PropertyKey]) count += 1;
    }
  });
  return count;
}

const point = { x: 1, y: 2, z: 3 };
console.log(JSON.stringify(pickKeys(point, ["x", "z"])));
const picked = pickReduce(point, ["y"]);
console.log(picked.y, JSON.stringify(picked));
const add3 = (a: number, b: number, c: number) => a + b + c;
console.log(partialApply(add3, 1, 2)(3));
console.log(JSON.stringify(loosen({ a: 1 })));
console.log(frozenName({ name: "ro" }), frozenName({}), requiredName({ name: "req" }));
const rows = [{ id: 1, on: true }, { id: 2, on: false }, { id: 3, on: true }];
console.log(countMatching(rows, (row) => row.id > 1));
console.log(countMatching(rows, { on: true }));
console.log(countMatching(rows, ["id", 2]));
console.log(countMatching(rows, "on"));
console.log(countMatching([0, 1, 2]));
