// Module variables whose generic class instance has no annotation.
export {};
class Stack<T> {
  private items: T[] = [];
  push(x: T): void {
    this.items.push(x);
  }
  get size(): number {
    return this.items.length;
  }
}
class Pair<A, B> {
  constructor(
    public a: A,
    public b: B,
  ) {}
}
const s = new Stack<number>();
const p = new Pair("x", 2);
const e = new Stack();
let t = new Stack<string>();
function g(): number {
  return s.size + p.b + t.size;
}
function h(): void {
  t = new Stack();
  t.push("a");
  s.push(1);
  const q = new Stack<number>();
  q.push(2);
  console.log(q.size, p.a);
}
h();
console.log(g());
