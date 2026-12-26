// A container of a type parameter handed to code that takes it without its
// type. Reading a copy is the same as reading the container itself; writing to
// one, or keeping it, is not.
const kept: unknown[][] = [];
function keep(values: unknown[]): void {
  kept.push(values);
}
function size(values: unknown[]): number {
  return values.length;
}

function counted<T>(items: T[]): number {
  return size(items) + 1;
}
function last<T>(items: T[]): number {
  keep(items);
  return items.push(items[0]);
}
function middle<T>(items: T[]): number {
  return last(items) + items.length;
}
function start<T>(items: T[]): number {
  return middle(items) + items.length;
}
function only<T>(items: T[]): number {
  keep(items);
  return items.length;
}

const xs = [1, 2];
console.log(counted(xs), start(xs), xs.length, kept[0].length);
xs.push(9);
console.log(kept[0].length, kept[0] === (xs as unknown));
kept[0].push(7);
console.log(xs.length, xs[4]);
const ys = ["a"];
console.log(only(ys));
ys.push("b");
kept[1].push("c");
console.log(kept[1].length, ys.length, ys.join());

// Functions that call each other around take one decision, whichever is first.
function even<T>(items: T[], at: number): number {
  return at === 0 ? size(items) : odd(items, at - 1);
}
function odd<T>(items: T[], at: number): number {
  return at === 0 ? -size(items) : even(items, at - 1);
}
function evenKept<T>(items: T[], at: number): number {
  return at === 0 ? items.push(items[0]) : oddKept(items, at - 1);
}
function oddKept<T>(items: T[], at: number): number {
  if (at === 0) keep(items);
  return evenKept(items, at === 0 ? 0 : at - 1);
}
console.log(even([1, 2, 3], 4), odd(["a"], 2));
const zs = [true];
console.log(evenKept(zs, 3), zs.length, kept[2].length, kept[2] === (zs as unknown));

// A function handed on to code that calls it with any arguments still gets all
// of them.
function logged(run: (...args: unknown[]) => unknown): (...args: unknown[]) => unknown {
  return (...args: unknown[]) => run(...args);
}
function relay<A extends unknown[], R>(run: (...args: A) => R): (...args: unknown[]) => unknown {
  return logged(run as (...args: unknown[]) => unknown);
}
console.log(relay((a: number, b: string) => `${a}${b}`)(1, "z"));

// What a callback answers is of `T` only by the word of the function that
// returns it. Its caller hands the value on as it is.
function rebuild<T>(value: any, answer?: (value: any) => any): T {
  const given = answer?.(value);
  if (given !== undefined) return given;
  if (typeof value !== "object" || value === null) return value;
  const built: any = {};
  for (const key of Object.keys(value)) built[key] = rebuild(value[key], answer);
  return built;
}
function replaced<T>(value: T, answer: (value: any) => any): T {
  return rebuild(value, answer);
}
function copied<T>(value: T): T {
  return rebuild(value);
}
const counts = { a: 1, b: 2, c: 3 };
console.log(JSON.stringify(replaced(counts, (value) => (value === 3 ? null : undefined))));
console.log(JSON.stringify(replaced(counts, (value) => (value === 2 ? "two" : undefined))));
const again = copied(counts);
again.a += 1;
console.log(JSON.stringify(again), counts.a, copied(5) + 1);

// A list put straight where its type is not known is the list everybody has.
const shelf: unknown[][] = [[]];
const named: { last: unknown[] } = { last: [] };
const byKey = new Map<string, unknown[]>();
function shelve<T>(items: T[]): void {
  shelf.push(items);
}
function first<T>(items: T[]): void {
  shelf[0] = items;
}
function lastOf<T>(items: T[]): void {
  named.last = items;
}
function file<T>(items: T[], key: string): void {
  byKey.set(key, items);
}
const ws = [1];
shelve(ws);
first(ws);
lastOf(ws);
file(ws, "w");
ws.push(2);
console.log(shelf[0].length, shelf[1].length, named.last.length, byKey.get("w")?.length);
byKey.get("w")?.push(3);
console.log(ws.length, ws[2], shelf[1] === (ws as unknown));
