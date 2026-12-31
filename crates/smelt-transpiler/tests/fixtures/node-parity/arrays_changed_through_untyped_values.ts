// An array of numbers, records or functions that an `any` or an `unknown` holds is the one
// array: every operation of either name is seen through the other.
const nums: number[] = [3, 1, 2];
function assign(b: unknown, more: object): void { if (Array.isArray(b)) Object.assign(b, more); }
assign(nums, { 0: 42 });
console.log(nums);
console.log(Object.assign(nums, { 1: 7 }) === nums, nums);

// A deleted slot is a hole.
function remove(b: any, key: string): boolean { return Reflect.deleteProperty(b, key); }
console.log(remove(nums, "1"), nums, nums.length, 1 in nums);

const words: string[] = ["x", "y", "z", "w"];
function within(b: any): unknown { return b.copyWithin(1, 0, 2); }
console.log(within(words) === words, words);
function copies(b: any): void {
  console.log(b.toReversed(), b.toSorted(), b.toSpliced(1, 2, "v"), b.with(-1, "u"), b.copyWithin.length);
  try { b.with(9, "t"); } catch (error) { console.log((error as Error).name, (error as Error).message); }
}
copies(words);
console.log(words);

// Past the end: the array grows, one slot or more.
type Pair = { n: number };
const rows: Pair[] = [{ n: 1 }];
function grow(b: any): void { b[1] = { n: 2 }; b[b.length] = { n: 3 }; }
grow(rows);
console.log(rows, rows.length);
function far(b: any): void { b[5] = 9; }
far(nums);
console.log(nums, nums.length);

// A value of a map may be missing.
const held = new Map<string, unknown>([["rows", rows]]);
const found = held.get("rows");
if (Array.isArray(found)) {
  found[0] = { n: 10 };
  found.push({ n: 4 });
  found.length = 3;
}
console.log(rows);

// A list of functions.
type Step = (n: number) => number;
const steps: Step[] = [(n) => n + 1];
const box: unknown = steps;
function add(b: any): void { b.push((n: number) => n * 10); b[0] = (n: number) => n + 5; }
add(box);
console.log(steps.length, steps.reduce((n, step) => step(n), 1));
steps.push((n) => n - 1);
console.log((box as any).length, (box as any)[2](7));

// One that grows while it is walked.
function walk(b: unknown): number {
  let seen = 0;
  for (const _ of b as Iterable<unknown>) { seen++; if (seen < 5) rows.push({ n: seen }); }
  return seen;
}
console.log(walk(rows), rows.length);

// What a type parameter stands for.
function cut<T>(value: T): number {
  if (!Array.isArray(value)) return -1;
  value.splice(0, 1);
  value.reverse();
  value.push(value[0]);
  return value.length;
}
const few = [1, 2, 3];
console.log(cut(few), few, cut("none"));

// The same of an array that nothing else has seen untyped.
function behead<T>(value: T): void { if (Array.isArray(value)) value.splice(0, 1); }
const whole: string[] = ["a", "b", "c"];
behead(whole);
console.log(whole);
