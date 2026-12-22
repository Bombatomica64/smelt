// A `U | number` union narrowed by a guard past every arm that names the
// narrowed type: only the `U` arm can still hold the value, so it is read
// back at the narrowed type from the value the arm holds. An arm that names
// the type (`number`) is still taken directly.

function orZero<T>(value: T, use: boolean): T | number {
  return use ? value : 0;
}

function describe<U>(input: U, use: boolean): string {
  const either = orZero(input, use);
  if (typeof either === "string") {
    return "string " + either.length + " " + either.toUpperCase();
  }
  if (typeof either === "boolean") {
    return "boolean " + (either ? "yes" : "no");
  }
  if (typeof either === "number") {
    return "number " + (either + 1);
  }
  if (Array.isArray(either)) {
    return "array " + either.length;
  }
  return typeof either;
}

console.log(describe("ab", true), describe("ab", false));
console.log(describe(true, true), describe(false, true));
console.log(describe(4, true), describe([1, 2, 3], true), describe({ k: 1 }, true));
