// One object, list, set or map passed to two parameters of a call.
function objects(a: { v: number }, b: { v: number }): number {
  b.v = 4;
  a.v += 1;
  return a.v;
}
const cell = { v: 1 };
console.log(objects(cell, cell), cell.v);

function lists(a: number[], b: number[]): string {
  b.push(4);
  a[0] += 1;
  return a.join() + "|" + b.join();
}
const list = [1];
console.log(lists(list, list), list.join());

function dicts(a: Record<string, number>, b: Record<string, number>): string {
  b["x"] = 4;
  a["x"] += 1;
  return JSON.stringify(a);
}
const dict: Record<string, number> = { x: 1 };
console.log(dicts(dict, dict), dict["x"]);

function sets(a: Set<number>, b: Set<number>): number {
  a.add(1);
  b.add(2);
  return a.size;
}
const set = new Set<number>();
console.log(sets(set, set), set.size);

function maps(a: Map<string, number>, b: Map<string, number>): number {
  a.set("x", 1);
  b.set("y", 2);
  return a.size;
}
const map = new Map<string, number>();
console.log(maps(map, map), map.size);

// One written, one only read; a parameter handed on twice; a generic call.
function appendAll(into: number[], from: readonly number[]): number {
  const count = from.length;
  for (let i = 0; i < count; i++) into.push(from[i]!);
  return into.length;
}
console.log(appendAll(list, list), list.join());
function twice(xs: number[]): string {
  return lists(xs, xs);
}
console.log(twice(list), list.join());
function swap<T>(a: T[], b: T[]): void {
  const first = a[0]!;
  a[0] = b[1]!;
  b[1] = first;
}
swap(list, list);
console.log(list.join());
const local = (a: number[], b: number[]): number => a.push(1) + b.push(2);
console.log(local(list, list), list.length);
