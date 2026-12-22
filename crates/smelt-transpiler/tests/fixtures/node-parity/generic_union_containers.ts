class Tag { constructor(public name: string) {} }
function grown<T>(value: T, count: number): (T | number)[] { return [value, count]; }
function table<T>(value: T, count: number): Map<string, T | number> {
  return new Map<string, T | number>([["v", value], ["n", count]]);
}
function record<T>(value: T, count: number): Record<string, T | number> { return { v: value, n: count }; }
function set<T>(value: T, count: number): Set<T | number> { return new Set<T | number>([value, count]); }
function beside<T>(value: T, count: number): [T, T | number] { return [value, count]; }
function either<A, B>(a: A, b: B): (A | B)[] { return [a, b]; }
function turned<A, B>(a: A, b: B): (A | B)[] { return either(b, a); }
async function later<T>(value: T, count: number): Promise<(T | number)[]> { return [value, count]; }
const tag = new Tag("a");
const list = grown(tag, 1);
console.log(list[0] === tag, list[1]);
tag.name = "b";
const head = list[0];
console.log(head instanceof Tag ? head.name : head);
const map = table(tag, 2);
console.log(map.get("v") === tag, map.get("n"));
const rec = record("s", 2);
console.log(rec.v, rec.n);
console.log(set(tag, 3).has(tag), set("x", 3).has("y"));
const pair = beside(tag, 4);
console.log(pair[0] === tag, pair[1]);
console.log(either("s", 1), turned("s", 1), turned(true, "t"));
const mine: number[] = [1];
const nest = grown(mine, 5);
mine.push(2);
console.log(nest[0], nest.length);
function gaps<T>(value: T, count: number): (T | number | undefined)[] { return [value, undefined, count]; }
function nulls<T>(value: T, count: number): (T | number | null)[] { return [value, null, count]; }
function layered(u: string | number, n: string | null, v: string | undefined): void {
  console.log(grown(u, 1), grown(n, 1), grown(v, 1));
  console.log(gaps(u, 1), gaps(n, 1), gaps(v, 1));
  console.log(nulls(u, 1), nulls(n, 1), nulls(v, 1));
}
layered("u", "n", "v");
layered(1, null, undefined);
async function run(): Promise<void> {
  const got = await later(tag, 6);
  console.log(got[0] === tag, got[1]);
}
run();
