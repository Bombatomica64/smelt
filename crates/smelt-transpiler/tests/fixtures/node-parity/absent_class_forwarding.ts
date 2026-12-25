// A generic function forwards a class value whose parameter holds `null`.
class Stack<T> {
  items: T[] = [];
  push(item: T): number { return this.items.push(item); }
  top(): T | undefined { return this.items[this.items.length - 1]; }
  nulls(): number { let n = 0; for (const i of this.items) if (i === null) n++; return n; }
  find(item: T): number { return this.items.indexOf(item); }
}
class Named<T> extends Stack<T> {
  label: T;
  constructor(label: T) { super(); this.label = label; }
  unnamed(): boolean { return this.label === null; }
}
class Pair<A, B> {
  a: A; b: B;
  constructor(a: A, b: B) { this.a = a; this.b = b; }
  swap(): Pair<B, A> { return new Pair(this.b, this.a); }
  blank(): string { return `${this.a === null} ${this.b === null}`; }
}
function fill<T>(s: Stack<T>, ...items: T[]): Stack<T> { for (const i of items) s.push(i); return s; }
function make<T>(a: T, b: T): Stack<T> { return fill(new Stack<T>(), a, b); }
function count<T>(s: Stack<T>): number { return inner(s) + 1; }
function inner<T>(s: Stack<T>): number { return s.nulls(); }
const s = make<string | null>("a", null);
console.log(s.nulls(), count(s), s.top(), s.find(null), s.items);
const t = make(1, 2);
console.log(t.nulls(), count(t), t.top());
const n = new Named<number | null>(null);
fill(n, 1, null, null);
console.log(n.nulls(), n.unnamed(), n.top(), n instanceof Stack, n);
const m: Stack<number | null> = n;
console.log(m === n, count(m));
const p = new Pair<number | null, string>(null, "x");
console.log(p.blank(), p.swap().blank(), p.swap(), new Pair(1, 2).blank());
const byName: Record<string, Stack<string | null>> = { s };
byName["s"].push(null);
console.log(s.nulls(), byName["s"] === s);
