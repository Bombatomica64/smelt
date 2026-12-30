// The same in slots of generic interfaces, which take their arguments by reference, and on
// a record the method writes to.
class Box { constructor(public n: number) {} }
interface Target<T, V> { get(this: T): V; set(this: T, value: V): void; init?(this: T, value: V): V }
const t: Target<Box, number> = {
  get() { return this.n; },
  set(value) { this.n = value; },
};
const b = new Box(3);
t.set.call(b, t.get.call(b) + 4);
console.log(b.n, t.init === undefined, t.set.length);
type Lit = { twice(this: Box, by: number): number };
const l: Lit = { twice(by) { return this.n * by; } };
console.log(l.twice.call(b, 2), l.twice.apply(new Box(5), [3]));
interface Counter { n: number; bump(this: Counter, by: number): number }
const c: Counter = { n: 1, bump(by) { this.n += by; return this.n; } };
console.log(c.bump(4), c.bump(1), c.n);
export {};
