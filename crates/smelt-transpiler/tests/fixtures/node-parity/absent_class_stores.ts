// Fields that hold a class parameter beside another absent value.
class Queue<T> {
  private held: (T | undefined)[] = [];
  add(v: T): void { this.held.push(v); }
  next(): T | undefined { return this.held.shift(); }
  has(v: T): boolean { return this.held.includes(v); }
}
const q = new Queue<number | null>();
q.add(null); q.add(1);
console.log(q.has(null), q.has(2));
console.log(q.next(), q.next(), q.next());
class Memo<K, V> {
  last?: V;
  key: K | null = null;
  private make: (k: K) => V;
  constructor(make: (k: K) => V) { this.make = make; }
  get(k: K): V { if (this.key === null || this.key !== k) { this.key = k; this.last = this.make(k); } return this.last as V; }
  peek(): string { return this.last === undefined ? "none" : this.last === null ? "null" : "value"; }
}
const memo = new Memo<string, number | null>((k) => (k === "a" ? null : k.length));
console.log(memo.peek(), memo.get("a"), memo.peek(), memo.get("bcd"), memo.peek());
