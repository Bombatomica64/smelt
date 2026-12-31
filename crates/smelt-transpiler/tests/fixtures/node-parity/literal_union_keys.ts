/** Unions of string literals as the keys of generic functions, also in a tuple that is spread into a call. */
type Mode = "fast" | "slow";
type Key = "a" | "b";
interface Row { a: number; b: string }
function pick<T, K extends keyof T>(row: T, key: K): T[K] { return row[key]; }
function picks<T, K extends keyof T>(row: T, keys: K[]): T[K][] { return keys.map((key) => row[key]); }
function tagged<T, A extends keyof T, B extends keyof T>(row: T, a: A, _b: B): T[A] { return row[a]; }
function groupBy<T, K extends PropertyKey>(items: T[], by: (item: T) => K): Record<K, T[]> {
  const out = {} as Record<K, T[]>;
  for (const item of items) (out[by(item)] ??= []).push(item);
  return out;
}
function countBy<K extends string>(items: K[]): Map<K, number> {
  const out = new Map<K, number>();
  for (const item of items) out.set(item, (out.get(item) ?? 0) + 1);
  return out;
}
function same<K extends PropertyKey>(key: K): K { return key; }
function keyOf(n: number): Key { return n > 1 ? "b" : "a"; }
function modeOf(n: number): Mode { return n % 2 ? "fast" : "slow"; }
const keys: Key[] = ["a", "b"];
const row: Row = { a: 1, b: "two" };
const head: [Row, Key] = [row, "a"];
console.log(pick(row, keyOf(1)), pick(row, keys[1]), picks(row, keys), tagged(...head, "b"));
console.log(groupBy([1, 2, 3], modeOf), countBy(keys), same(keyOf(2)), same(keys[0]));
const totals: Record<Mode, number> = { fast: 1, slow: 2 };
const modes: Mode[] = ["slow", "fast"];
for (const mode of modes) totals[mode] += 1;
console.log(totals, JSON.stringify(totals), JSON.stringify(modes), Object.fromEntries(modes.map((mode) => [mode, 1])));
console.log(modes.slice().sort((x, y) => x.localeCompare(y)), "fast lane".startsWith(modes[1]), "a-slow-b".split(modes[0]), "slow".indexOf(modes[0]));
const held: { [K in Key]?: Mode } = {};
for (const key of keys) held[key] = modes[0];
console.log(held, keys.map((key) => key in row), Object.keys(held).length);
