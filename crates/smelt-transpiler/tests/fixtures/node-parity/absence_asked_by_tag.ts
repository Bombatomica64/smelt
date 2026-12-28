// A value of a type parameter answers `=== null` and `=== undefined` where it is, in
// each form the compiler writes the test.
function rank<T>(value: T): number {
  if (value === null) {
    return 1;
  }
  if (value === undefined) {
    return 2;
  }
  return typeof value === "object" ? 3 : 0;
}

function rankAny(value: any): number {
  if (value === null) {
    return 1;
  }
  return value === undefined ? 2 : 0;
}

function order<T>(left: T, right: T): string {
  const [a, b] = [rank(left), rank(right)];
  return a === b ? `both ${a}` : `${a} and ${b}`;
}

function kept<T>(items: T[]): T[] {
  const out: T[] = [];
  for (const item of items) {
    if (item !== null && item !== undefined) out.push(item);
  }
  return out;
}

const words: (string | null | undefined)[] = ["a", null, "b", undefined];
console.log(words.map((word) => rank(word)).join(","));
console.log(order<unknown>(null, undefined), order(1, 2), order<object | null>({ a: 1 }, null));
console.log(kept(words).join("|"), kept([0, 1]).length, kept<unknown>([null, "", undefined, 0]).length);
console.log(rankAny("x"), rankAny(null), rankAny(undefined), rankAny([1]), rankAny(words[9]));
