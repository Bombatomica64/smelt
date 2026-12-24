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

// Inside the call each name sees the other's writes, and the caller sees both.
function seen(a: { v: number }, b: { v: number }): string {
  a.v = 7;
  const through = b.v;
  b.v = through + 1;
  return through + "," + a.v;
}
const first = { v: 1 };
const second = first;
console.log(seen(first, second), first.v, second.v);
interface Holder { p: { v: number }; xs: number[]; d: Record<string, number> }
const holder: Holder = { p: { v: 1 }, xs: [1], d: { x: 1 } };
console.log(seen(holder.p, holder.p), holder.p.v);
console.log(lists(holder.xs, holder.xs), holder.xs.join());
console.log(dicts(holder.d, holder.d), holder.d["x"]);
const alias = list;
console.log(lists(list, alias), list.join() === alias.join(), list.length);

// Through a method, and three times in one call.
class Merger {
  merge(a: number[], b: number[]): number {
    a.push(b.length);
    b.push(a.length);
    return a.length;
  }
}
const few = [1];
console.log(new Merger().merge(few, few), few.join());
function three(a: number[], b: number[], c: number[]): string {
  a.push(1);
  b.push(2);
  c.push(3);
  return b.join();
}
console.log(three(few, few, few), few.length);

// The object itself beside one of its fields, both ways round.
interface Owner { d: Record<string, number>; xs: number[]; inner: { ys: number[] } }
function whole(o: Owner, d: Record<string, number>): string { d["x"] = 4; o.d["x"] += 1; o.xs = [9]; return `${d["x"]}`; }
function part(d: Record<string, number>, o: Owner): string { o.d["x"] += 1; d["x"] += 1; return `${o.d["x"]}`; }
const owner: Owner = { d: { x: 1 }, xs: [1], inner: { ys: [1] } };
console.log(whole(owner, owner.d), owner.d["x"], owner.xs.join());
console.log(part(owner.d, owner), owner.d["x"]);
console.log(lists(owner.inner.ys, owner.inner.ys), owner.inner.ys.join());

// A method that is handed two fields of its own object and writes a third.
class Store {
  xs: number[] = [1];
  n = 0;
  fill(to: number[], from: number[]): string {
    to.push(5);
    from[0] += 1;
    this.n = to.length;
    this.xs.push(6);
    return to.join();
  }
  run(): string { return this.fill(this.xs, this.xs); }
}
const store = new Store();
console.log(store.run(), store.xs.join(), store.n);
console.log(lists(store.xs, store.xs), store.xs.join());

// A closure hands on the container it captures, once and twice.
function calledTwice(name: string, f: () => string): void { console.log(name, f(), f()); }
function grow(a: number[]): string { a.push(a.length); return a.join(); }
function mark(d: Record<string, number>): string { d["n"] = (d["n"] ?? 0) + 1; return JSON.stringify(d); }
const kept: number[] = [];
calledTwice("grow", () => grow(kept));
calledTwice("both", () => lists(kept, kept));
const marks: Record<string, number> = {};
calledTwice("mark", () => mark(marks));
let replaced: number[] = [7];
calledTwice("replaced", () => grow(replaced));
replaced = [8];
calledTwice("replaced", () => grow(replaced));
console.log(kept.join(), marks["n"], replaced.join());

// The callee replaces the variable, and the field, the container came from.
let slot: number[] = [1];
const swapSlot = (a: number[]): string => { slot = [9]; a.push(2); return a.join(); };
console.log(swapSlot(slot), slot.join());
const box: Owner = { d: {}, xs: [1], inner: { ys: [] } };
function swapField(a: number[]): string { box.xs = [9]; a.push(2); return a.join(); }
console.log(swapField(box.xs), box.xs.join());
