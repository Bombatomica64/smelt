// Each absence, arm and element of a union keeps its own value and type.
export {};
type P = string | number | number[] | null;

// `default` is reached by what no label before it named.
function kind(v: string | number | boolean | null | undefined): string {
  switch (typeof v) {
    case "string":
    case "number":
      return `text ${v}`;
    case "undefined":
      return "missing";
    default:
      return v === null ? "null" : v ? "yes" : "no";
  }
}
console.log(kind("a"), kind(1), kind(undefined), kind(null), kind(true), kind(false));

// What a narrowing leaves is stored and passed on with its `null`.
function items(v: P): number[] | null {
  if (typeof v === "object") {
    const held: number[] | null = v;
    return held;
  }
  return [v.toString().length];
}
const list = [3, 4];
console.log(items(list) === list, items(null), items("abc"), items(12));
function last(v: P): number | undefined {
  if (typeof v !== "object") return undefined;
  const kept = [v];
  kept[0]?.push(9);
  return kept[0]?.length;
}
console.log(last(list), last(null), last("x"), list);

// Beside an iterable, a list of the same elements is one more iterable.
function* count(n: number): Iterable<number> { for (let i = 0; i < n; i++) yield i; }
function either(entries: Iterable<number> | undefined, spare: number[]): number {
  let sum = 0;
  for (const n of entries ?? spare) sum += n;
  return sum;
}
console.log(either(count(4), [10]), either(undefined, [10, 5]), either(new Set([2]), []));
function pick(entries: Iterable<number>, spare: Set<number>, first: boolean): number[] {
  const chosen = first ? entries : spare;
  return [...chosen, ...(first ? spare : entries)];
}
console.log(pick([1, 2], new Set([7]), true), pick([1, 2], new Set([7]), false));

// The elements of a set of strings and of a list of numbers, in one variable.
function mixed(v: Set<string> | number[]): (string | number)[] {
  const out: (string | number)[] = [];
  for (const x of v) out.push(typeof x === "string" ? x.toUpperCase() : x + 1);
  return out;
}
console.log(mixed(new Set(["a", "b"])), mixed([1, 2]));
