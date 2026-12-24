// The list of a rest argument, and array literals, at the T the call resolves.
class Stack<T> {
  items: T[] = [];
  push(item: T): number { return this.items.push(item); }
}
class Named<T> extends Stack<T> { label: string; constructor(label: string) { super(); this.label = label; } }
function fill<T>(s: Stack<T>, ...items: T[]): Stack<T> { for (const i of items) s.push(i); return s; }
function fillAll<T>(s: Stack<T>, items: T[]): Stack<T> { for (const i of items) s.push(i); return s; }
function all<T>(...items: T[]): T[] { items.push(items[0]); return items; }
const u = new Stack<number | string>(); fill(u, 1, 2); fill(u, "a"); fill(u); fill(u, 3, "b"); console.log(u.items, fill(u, 1) === u);
const n = new Named<number | null>("n"); fill(n, 1, 2); fill(n, null, 3); fill(n, null); console.log(n.items, fill(n, 4) === n);
fillAll(u, [7, 8]); fillAll(n, [1, null]); fillAll(n, [5]); console.log(u.items.length, n.items);
const o = { id: 1 }; const kept = all<{ id: number } | null>(o, null); kept[0]!.id = 5; console.log(o, kept);
const p = all<number | string>(1, 2); p.push("z"); console.log(p, all(1, undefined), all([1], [2]));
const plain = new Named<number>("p"); console.log(fill(plain, 1, 2) === plain, plain.items);
