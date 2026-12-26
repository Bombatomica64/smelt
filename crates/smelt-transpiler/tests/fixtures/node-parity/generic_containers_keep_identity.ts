// A list, set or map of a type parameter where any value goes is the caller's
// own object there, and the function keeps its type parameter.
const kept: unknown[] = [];
const rowsKept: unknown[][] = [];
function hold<T>(xs: T[]): T { kept.push(xs); return xs[0]; }
function holdSet<T>(xs: Set<T>): boolean { kept.push(xs); return true; }
function holdMap<K, V>(xs: Map<K, V>, k: K): V | undefined { kept.push(xs); return xs.get(k); }
function keepsRow<T>(row: T[]): T { rowsKept.push(row); return row[0]; }
function keepsRows<T>(all: unknown[][], rows: T[][]): number { all.push(...rows); return rows.length; }
function asUnknowns<T>(xs: T[]): unknown[] { return xs; }
function fillIt(xs: unknown[]): void { xs[0] = 42; xs.push(7); }
function through<T>(xs: T[]): T[] { fillIt(xs as unknown[]); return xs; }
function nested<T>(xs: T[][]): T { kept.push(xs); return xs[0][0]; }

const nums = [1, 2, 3];
console.log(hold(nums));
nums.push(4);
(kept[0] as number[]).push(5);
console.log(kept[0], nums, kept[0] === nums);
const words = new Set(["a"]);
holdSet(words); words.add("b"); (kept[1] as Set<string>).add("c");
console.log(kept[1], words, kept[1] === words);
const ages = new Map([["x", 1]]);
console.log(holdMap(ages, "x")); ages.set("y", 2); (kept[2] as Map<string, number>).set("z", 3);
console.log(kept[2], ages, kept[2] === ages);
const row = [true];
console.log(keepsRow(row)); row.push(false); rowsKept[0].push(true);
console.log(rowsKept, row, rowsKept[0] === row);
const table = [["p"], ["q"]];
const all: unknown[][] = [];
console.log(keepsRows(all, table)); table[0].push("later"); all[1].push("back");
console.log(all, table, all[0] === table[0]);
const u = asUnknowns(nums); u.push(9); nums.push(10);
console.log(u, nums, u === nums);
console.log(through(nums) === nums, nums);
console.log(nested(table)); (kept[3] as string[][])[0].push("deep"); table.push(["r"]);
console.log(kept[3], table);

// An array of any values read as a list of the parameter is that array.
function takes<T>(xs: any[], one: T): T[] { const l: T[] = xs; l.push(one); return l; }
function reads<T>(o: any, one: T): T[] { const l: T[] = o.xs; l.push(one); return l; }
function readsRows<T>(xs: any[], one: T): T[][] { const l = xs as T[][]; l[0].push(one); return l; }
function takesNumbers(xs: any[]): number[] { const l: number[] = xs; l.push(5); return l; }
const raw: any[] = [1, 2];
const got = takes<number>(raw, 5);
raw.push(6); got.push(7);
console.log(raw, got, (raw as unknown) === got);
const box: any = { xs: ["a"] };
const read = reads<string>(box, "b");
box.xs.push("c"); read.push("d");
console.log(box, read, box.xs === read);
const nest: any[] = [[1], [2]];
const typed = readsRows<number>(nest, 3);
nest[0].push(4); typed[1].push(5); typed.push([6]);
console.log(nest, typed);
const plain: any[] = [1, 2];
const numbers = takesNumbers(plain);
plain.push(6); numbers.push(7);
console.log(plain, numbers, (plain as unknown) === numbers);

// The shapes of es-toolkit and Remeda.
function flattenAll(rows: readonly unknown[]): unknown[] {
  const out: unknown[] = [];
  for (const row of rows) { if (Array.isArray(row)) out.push(...row); else out.push(row); }
  return out;
}
function limited(run: (...args: any[]) => Promise<any>): (...args: any[]) => Promise<any> {
  return (...args: any[]) => run(...args);
}
async function flatMapEach<T, R>(items: readonly T[], each: (item: T, index: number) => Promise<R[]>, limit?: number): Promise<R[]> {
  if (limit != null) each = limited(each) as typeof each;
  const rows = await Promise.all(items.map(each));
  return flattenAll(rows) as R[];
}
function fillWith<T, U>(items: Array<T | U>, value: U, start = 0, end = items.length): Array<T | U> {
  for (let i = start; i < end; i++) items[i] = value;
  return items;
}
function zipWithAll<T, R>(first: readonly T[], ...rest: any[]): R[] {
  const lists = [first, ...rest.slice(0, -1)];
  const combine = rest[rest.length - 1] as (...items: any[]) => R;
  const out: R[] = [];
  for (let i = 0; i < first.length; i++) out.push(combine(...lists.map((list: any) => list[i]), i));
  return out;
}
function purried(run: (...args: any[]) => unknown, args: readonly unknown[]): unknown {
  return args.length === 2 ? run(...args) : (data: unknown) => run(data, ...args);
}
function grouped<T>(data: readonly T[], keyOf: (item: T, index: number, data: readonly T[]) => string): Record<string, T[]> {
  return purried(groups, [data, keyOf]) as Record<string, T[]>;
}
function groups(data: any, keyOf: any): any {
  const out: Record<string, unknown[]> = {};
  for (let i = 0; i < data.length; i++) (out[keyOf(data[i], i, data)] ??= []).push(data[i]);
  return out;
}
async function main(): Promise<void> {
  const one = [1], two = [2];
  const flat = await flatMapEach([one, two], async (item) => [item, item], 2);
  one.push(10); flat[2].push(20);
  console.log(flat, flat[0] === one, flat[3] === two, two);
  const slots: Array<number[] | string> = ["x", "y", "z"];
  const filled = fillWith<string, number[]>(slots, one, 1);
  one.push(11);
  console.log(filled, filled === slots, slots[1] === one);
  const zipped = zipWithAll<number[], unknown[]>([one, two], ["a", "b"], (list: number[], word: string, at: number) => { list.push(at); return [list, word]; });
  console.log(zipped, zipped[0][0] === one, one, two);
  const data = [one, two];
  let seen: readonly number[][] = [];
  const byLength = grouped(data, (item, _index, all) => { seen = all; return `n${item.length}`; });
  data.push([3]); one.push(12);
  console.log(byLength, seen === data, seen.length, byLength["n4"][0] === one);
}
main();
