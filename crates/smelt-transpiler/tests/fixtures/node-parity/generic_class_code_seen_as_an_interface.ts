// What a generic class answers by code, seen through an interface.
class Cell<T> {
  count = 1;
  held: T;
  constructor(held: T) { this.held = held; }
  get value(): T { return this.held; }
  get double(): number { return this.count * 2; }
  give(): T { return this.held; }
  take(next: T): void { this.held = next; }
  bump(): number { this.count += 1; return this.count; }
}

// None of these names the parameter at another type than `unknown`: one object.
interface Open { count: number | string; readonly value: unknown; readonly double: number; bump(): number }
const first = new Cell<number>(4);
const open: Open = first;
open.count = 7;
console.log(first.count, open.count, open.value, open.double, open.bump(), first.count);
first.take(6);
console.log(open.value, typeof open.value);

// The parameter at the type of this instance.
interface Exact { readonly value: number; give(): number; take(next: number): void }
const second = new Cell<number>(4);
const exact: Exact = second;
console.log(exact.value + 1, exact.give() + 1);
exact.take(9);
console.log(second.value, exact.value, exact.give());

class Pair<K, T> extends Cell<T> {
  key: K;
  constructor(key: K, held: T) { super(held); this.key = key; }
}
const pair = new Pair<string, number>("k", 3);
const pairOpen: Open = pair;
const pairExact: Exact = pair;
pairOpen.count = 5;
pairExact.take(8);
console.log(pair.count, pairOpen.value, pairExact.give(), pair.key);
