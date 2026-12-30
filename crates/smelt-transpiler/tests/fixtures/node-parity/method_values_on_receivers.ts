// A method taken as a value runs on the receiver its call names, and on the
// instance it was read from only where the call names none.
class Counter {
  constructor(public n: number) {}
  add(by: number, unit: string): string { return `${this.n + by}${unit}`; }
  bump(by: number): void { this.n += by; }
  itself(): Counter { return this; }
  all(...parts: number[]): string { return `${this.n}/${parts.join()}`; }
}
class Loud extends Counter {
  add(by: number, unit: string): string { return super.add(by, unit).toUpperCase(); }
}
class Shelf<T> {
  items: T[] = [];
  put(item: T): number { return this.items.push(item); }
}
class Point {
  constructor(readonly x: number) {}
  shifted(by: number): number { return this.x + by; }
}

const one = new Counter(1);
const other = new Counter(50);
const add = one.add;
console.log(add.call(other, 2, "px"), add.apply(other, [3, "em"]), add.bind(other)(4, "pt"));
console.log(add.bind(other, 5)("vh"), add.bind(other, 6, "vw")());

const bump = one.bump;
bump.call(other, 7);
console.log(one.n, other.n);
console.log(one.itself.call(other) === other, one.itself() === one);

const all = one.all;
console.log(all.call(other, 1, 2), all.apply(other, [5]), all.call(other));

const table = { run: one.add };
console.log(table.run.call(other, 1, "s"));
function through(step: (by: number, unit: string) => string, on: Counter): string {
  return step.call(on, 1, "ms");
}
console.log(through(one.add, other), through(add, one));

const loud = new Loud(3);
console.log(loud.add.call(new Loud(4), 1, "db"));
const erased: any = one.add;
console.log(erased.call(other, 1, "a"), erased.apply(other, [1, "b"]));

const first = new Shelf<number>();
const second = new Shelf<number>();
const put = first.put;
put.call(second, 1);
put.call(second, 2);
first.put(9);
console.log(first.items, second.items);

const shifted = new Point(1).shifted;
console.log(shifted.call(new Point(10), 1), shifted.bind(new Point(20))(2));
