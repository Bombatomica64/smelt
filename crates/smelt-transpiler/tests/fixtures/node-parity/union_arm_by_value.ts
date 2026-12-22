// A union arm no guard can rule out statically, narrowed past by a `typeof`
// or `Array.isArray` guard: a free type parameter (`U` may hold any kind) and
// a type parameter a call binds to an erased value. Its run-time value is
// read back at the narrowed type, so a guard that matches it takes it; only
// an arm the target excludes outright throws the union-cast `TypeError`.

function orZero<T>(value: T, use: boolean): T | number {
  return use ? value : 0;
}

// `either` is `U | number`: `describe(4)` holds the number in the `U` arm.
function describe<U>(input: U): string {
  const either = orZero(input, true);
  if (typeof either === "number") {
    return "number " + (either + 1);
  }
  return typeof either;
}
console.log(describe(4), describe("ab"), describe({ k: 1 }), describe(true));

// The same call bound to an erased value.
const loose: any = JSON.parse('"text"');
const first = orZero(loose, true);
if (typeof first === "string") {
  console.log("string", first.length);
} else {
  console.log("other", typeof first);
}
const list: unknown = JSON.parse("[1,2]");
const second = orZero(list, true);
if (Array.isArray(second)) {
  console.log("array", second.length);
}

// Inside a `try`, the by-value read never throws.
try {
  console.log(describe(7), describe("xyz"));
} catch (error) {
  console.log("threw", error instanceof TypeError);
}
