// A generic function that reads an optional `T` after a presence test keeps
// its `T`, whatever shape the test takes.
function orElse<T>(v: T | null, other: T): T {
  return v === null ? other : v;
}
function early<T>(v: T | undefined, other: T): T {
  if (v === undefined) return other;
  return v;
}
function loose<T>(other: T, v?: T | null): T[] {
  if (v == null) return [other];
  return [v, other];
}
function both<T>(a: T | null, b: T | null, other: T): T {
  return a !== null && b !== null ? b : other;
}
function either<T>(a: T | null, b: T | null, other: T): T {
  if (a === null || b === null) return other;
  return a;
}
function truthy<T extends object>(v: T | null, other: T): T {
  if (!v) return other;
  return v;
}
function must<T>(v: T | null, name: string): T {
  if (v === null) throw new Error(`missing ${name}`);
  return v;
}
function each<T>(v: T | null, use: (value: T) => void): void {
  if (v !== null) use(v);
}
function firstPresent<T>(items: (T | null)[], other: T): T {
  for (const item of items) {
    if (item === null) continue;
    return item;
  }
  return other;
}

console.log(orElse(null, 3) + 1, orElse(4, 3), orElse("a", "b").toUpperCase());
console.log(early(undefined, "x"), early("y", "x"), early(0, 1), early("", "z") === "");
console.log(loose(1).join(), loose(1, 2).join(), loose(1, null).join(), loose("a", "b").join());
console.log(both(1, 2, 3), both(null, 2, 3), both(1, null, 3), either(1, 2, 3), either(1, null, 3));
each(5, (n) => console.log("each", n + 1));
each<number>(null, (n) => console.log("never", n));
console.log(firstPresent([null, 7, 8], 0), firstPresent<number>([null], 9));
try {
  console.log(must("here", "a"), must<string>(null, "b"));
} catch (error) {
  console.log((error as Error).message);
}

// The value that comes back is the caller's own object.
interface Point {
  x: number;
}
const origin: Point = { x: 0 };
const moved: Point = { x: 5 };
const picked = orElse<Point>(moved, origin);
picked.x += 1;
console.log(picked === moved, moved.x, truthy<Point>(null, origin) === origin, truthy(moved, origin).x);
const list = [1];
early(list, []).push(2);
console.log(list.length, orElse<number[]>(null, list) === list);

// `T` may itself hold an absent value, which the test then sees.
const nulls: (number | null)[] = [null, 4];
const gaps: (number | undefined)[] = [undefined, 4];
const mixed: (number | null | undefined)[] = [undefined, null, 4];
for (const n of nulls) {
  console.log(orElse<number | null>(n, 3), orElse(n, null));
}
for (const n of gaps) {
  console.log(early<number | undefined>(n, 3), early(n, undefined));
}
for (const n of mixed) {
  console.log(early<number | null | undefined>(n, 3), loose<number | null | undefined>(1, n).length);
}
console.log(orElse<unknown>(null, 2), early<unknown>(null, 2));

// Asserted, not tested: the absent value goes on as it is.
function assertPresent<T>(v: T | null): T {
  return v!;
}
function assertGiven<T>(v?: T): T {
  return v as T;
}
// An absent value is what the type it is asserted to be spells it as.
console.log(assertPresent<number | null>(null), assertGiven<string | undefined>(), assertGiven<{ id: number } | undefined>()?.id);
const given = { id: 1 };
assertGiven(given).id = 2;
console.log(given.id, assertPresent(given) === given);
console.log(assertPresent<unknown>(null), assertPresent(6), assertGiven<unknown>(), assertGiven("s"));
