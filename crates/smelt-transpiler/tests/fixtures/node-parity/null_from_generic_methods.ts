// The same in a class, over a recursive interface, in an async function and in a closure.
class Stack<T> {
  private items: T[] = [];
  push(item: T): void { this.items.push(item); }
  pop(): T | null { if (this.items.length === 0) { return null; } return this.items.pop()!; }
  peek(): T | null { return this.items.length > 0 ? this.items[this.items.length - 1]! : null; }
}
const s = new Stack<number>();
s.push(1);
console.log(s.peek(), s.pop(), s.pop(), s.pop() === null, s.pop() === undefined);
const t = new Stack<string | undefined>();
t.push(undefined);
console.log(t.peek(), t.pop(), t.pop());
interface Node_<T> { value: T; next: Node_<T> | null }
function cons<T>(value: T, next: Node_<T> | null): Node_<T> { return { value, next }; }
function head<T>(n: Node_<T> | null): T | null { return n ? n.value : null; }
function len<T>(n: Node_<T> | null): number { let c = 0; for (let k = n; k !== null; k = k.next) { c++; } return c; }
console.log(head(cons(1, null)), head<string>(null), len(cons("a", cons("b", null))));
async function later<T>(v: T, n: number): Promise<T | null> { if (n > 0) { return v; } return null; }
later(3, 1).then(async (v) => { console.log(v, await later("x", 0), (await later("x", 0)) === null); });
const pick = <T,>(items: T[], n: number): T | null => { const inner = (k: number): T | null => (k < items.length ? items[k]! : null); return inner(n); };
console.log(pick([1, 2], 1), pick(["a"], 4), pick([null, 1], 0));
