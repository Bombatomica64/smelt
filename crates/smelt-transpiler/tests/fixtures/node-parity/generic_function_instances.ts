// Generic functions whose Rust definition cannot carry a type parameter (`S`
// is named only by the predicate's claim and the return) are instantiated at
// each call's types, whether written as a declaration, a `const` arrow or a
// `const` function expression.

const partitionBy = <T, S extends T>(
  data: readonly T[],
  predicate: (value: T, index: number) => value is S,
): [S[], T[]] => {
  const kept: S[] = [];
  const rest: T[] = [];
  data.forEach((item, index) => {
    if (predicate(item, index)) kept.push(item);
    else rest.push(item);
  });
  return [kept, rest];
};

function firstOf<T, S extends T>(data: readonly T[], predicate: (value: T) => value is S): S | undefined {
  for (const item of data) {
    if (predicate(item)) return item;
  }
  return undefined;
}

const lastOf = function <T, S extends T>(data: readonly T[], predicate: (value: T) => value is S): S | undefined {
  let found: S | undefined;
  for (const item of data) {
    if (predicate(item)) found = item;
  }
  return found;
};

const doubled = <T,>(data: readonly T[]): T[] => [...data, ...data];

const isText = (value: string | number): value is string => typeof value === "string";
const isEven = (value: number, index: number): value is number => value % 2 === 0 && index >= 0;

const mixed: (string | number)[] = [1, "two", 3, "four", 5];
const [texts, all] = partitionBy(mixed, isText);
console.log(texts.join("+"), all.length, typeof texts[0]);
const [evens, odds] = partitionBy([1, 2, 3, 4, 5, 6], isEven);
console.log(evens.join(","), odds.join(","));
console.log(firstOf(mixed, isText), firstOf([1, 3], (value: number): value is number => value > 2));
console.log(lastOf(mixed, isText), lastOf(["a"], (value: string): value is string => value === "b"));
console.log(doubled(["x", "y"]).join(""), doubled([7]).length);
