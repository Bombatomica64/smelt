// A value crosses between `T | null` and `T | undefined` of a generic function
// entered with erased values: each absent value stays the one it is.

function given<T>(value?: T): string { return value === undefined ? "u" : value === null ? "n" : "v"; }
function orElse<T>(value: T | undefined, other: T): T { return value === undefined ? other : value; }
function orNull<T>(value: T | null, other: T): T { return value === null ? other : value; }
function lastOf<T>(items: T[], pred: (item: T) => boolean): T | null {
  let found: T | null = null;
  for (const item of items) { if (pred(item)) { found = item; } }
  return found;
}
function firstOf<T>(items: T[]): T | undefined { return items.length > 0 ? items[0] : undefined; }
function pick<T>(items: T[], at: number): T | null { return at < items.length ? items[at] : null; }
function show(value: unknown): string { return value === undefined ? "undefined" : value === null ? "null" : String(value); }
function run(n: number | null, u: number | undefined, both: number | null | undefined, text: string | null): void {
  console.log(given(n), given(u), given<number | null>());
  console.log(show(orElse(n, 1)), show(orElse(u, 1)), show(orNull(n, 2)), show(orNull(u, 2)));
  console.log(show(orElse(both, 1)), show(orNull(both, 2)), show(orElse(text, "t")), show(orNull(text, "t")));
}
run(null, undefined, null, null);
run(3, 4, undefined, "x");
run(3, 4, 5, "x");
const maybe: (number | undefined)[] = [undefined, 1];
const nulls: (number | null)[] = [null, 1];
const b = lastOf(maybe, (item) => item === undefined);
console.log(show(b), b === null, b === undefined, show(lastOf(maybe, (item) => item === 2)));
console.log(show(pick(maybe, 0)), show(pick(maybe, 1)), show(pick(maybe, 5)));
console.log(show(pick(nulls, 0)), show(pick(nulls, 1)), show(pick(nulls, 5)));
console.log(show(firstOf(nulls)), show(firstOf(maybe)), show(firstOf<number | null>([])));
