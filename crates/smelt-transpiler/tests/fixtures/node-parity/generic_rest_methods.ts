// A generic method with a rest parameter answers the types its call gives it.
class Bag<S> {
  readonly first: S;
  constructor(first: S) { this.first = first; }
  gather<T>(...items: T[]): T[] { return items; }
  after<T>(lead: T, ...items: T[]): T[] { return [lead, ...items]; }
  paired<T>(...items: T[]): [S, T][] { return items.map((item): [S, T] => [this.first, item]); }
  static all<T>(...items: T[]): T[] { return items; }
  static last<T>(count: number, ...items: T[]): T | undefined { return items[items.length - count]; }
}
class Order { total: number; constructor(total: number) { this.total = total; } }
const a = new Order(3), b = new Order(4);
const bag = new Bag("s");
const orders = bag.gather(a, b);
orders[0].total += 1;
console.log(a.total, orders[1] === b, orders.length);
console.log(bag.after(1, 2, 3).map((n) => n + 1), bag.after("x").length);
console.log(bag.paired(a, b).map(([s, o]) => s + o.total));
const every = Bag.all(a, b, a);
console.log(every[2] === a, every.reduce((sum, o) => sum + o.total, 0));
console.log(Bag.last(1, a, b)?.total, Bag.last(1), Bag.last(2, "p", "q"));
const rest = [a, b];
console.log(bag.gather(...rest)[1] === b, Bag.all(...rest, a).length, bag.after(a, ...rest)[2].total);
const mixed = bag.gather<number | string>(1, "two");
console.log(mixed.map((m) => typeof m));
const held: unknown = 5;
console.log(bag.gather(held, 1).length, bag.gather().length);
