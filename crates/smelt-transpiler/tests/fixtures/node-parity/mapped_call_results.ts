// Calls that answer a record, or a tuple, mapped from what they are given.
interface Point { readonly x: number; readonly y: number }
type Mutable<T> = { -readonly [K in keyof T]: T[K] };
function thaw<T extends object>(value: T): Mutable<T> { return value as Mutable<T>; }
function copyOf<T extends object>(value: T): Mutable<T> { return { ...value } as Mutable<T>; }
const given: Point = { x: 1, y: 2 };
const same = thaw(given), other = copyOf(given);
same.x = 5;
other.y = 9;
console.log(given.x, same === given, other, given);

type Nullable<T> = { [K in keyof T]: T[K] | null };
const kept: object[] = [];
function blank<T extends object>(value: T, drop: readonly (keyof T)[]): Nullable<T> {
  const out = { ...value } as Nullable<T>;
  for (const key of drop) out[key] = null;
  kept.push(out);
  return out;
}
const user = blank({ id: 1, name: "Ada" }, ["name"]);
console.log(user.name?.length, user.id === null ? "none" : user.id + 1, user);
user.name = "Bo";
console.log(kept[0] === user, kept);

type Patch<T> = { [K in keyof T]?: T[K] };
function changed<T extends object>(from: T, to: T): Patch<T> {
  const out: Patch<T> = {};
  for (const key of Object.keys(to) as (keyof T)[]) if (from[key] !== to[key]) out[key] = to[key];
  return out;
}
const delta = changed({ a: 1, b: "x", c: true }, { a: 1, b: "y", c: false });
console.log(delta, delta.b?.toUpperCase(), delta.a === undefined, "a" in delta, Object.keys(delta));

type Flags<T> = { [K in keyof T]: boolean };
const present = <T extends object>(value: T): Flags<T> =>
  Object.fromEntries(Object.entries(value).map(([key, item]) => [key, item != null])) as Flags<T>;
const flags = present({ host: "h", port: undefined as number | undefined });
console.log(flags.host && !flags.port, flags);

type Columns<T extends readonly unknown[]> = { [K in keyof T]: T[K][] };
function repeated<T extends readonly unknown[]>(times: number, ...row: T): Columns<T> {
  return row.map(cell => Array.from({ length: times }, () => cell)) as Columns<T>;
}
const [names, ages] = repeated(2, "Ada", 36);
names.push("Bo");
console.log(names.map(n => n.length), ages[0] * 2, ages);

type Items<T extends readonly (readonly unknown[])[]> = { -readonly [K in keyof T]: T[K] extends readonly (infer E)[] ? E : never };
function zipAll<T extends readonly (readonly unknown[])[]>(...lists: T): Items<T>[] {
  const size = Math.min(...lists.map(l => l.length));
  return Array.from({ length: size }, (_, i) => lists.map(l => l[i]) as Items<T>);
}
const rows = zipAll([1, 2], ["a", "b"], [true, false]);
for (const [n, s, b] of rows) console.log(n + 1, s + "!", !b);
rows[0][0] = 7;
console.log(rows, rows.length, rows[1][1].toUpperCase());

const held: unknown[][][] = [];
function zipLongest<T extends readonly (readonly unknown[])[]>(...lists: T): Items<T>[] {
  const size = Math.max(...lists.map(l => l.length));
  const out = Array.from({ length: size }, (_, i) => lists.map(l => l[i]));
  held.push(out);
  return out as Items<T>[];
}
const uneven = zipLongest([1, 2], ["a"]);
const head = uneven[0];
held[0][0][0] = 50;
held[0].push([7, "z"]);
console.log(uneven, head[0], uneven[0] === held[0][0], uneven === held[0]);
for (const [n, s] of uneven) console.log(n, s);
uneven[1][1] = "late";
console.log(held[0][1]);
