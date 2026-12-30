// A decorated method changes its own instance and answers it.
function traced<This, A extends unknown[], R>(value: (this: This, ...args: A) => R, context: ClassMethodDecoratorContext<This, (this: This, ...args: A) => R>) {
  return function (this: This, ...args: A): R { return value.call(this, ...args); };
}
class Counter {
  n = 0;
  list: number[] = [];
  @traced inc(by: number): number { this.n += by; this.list.push(by); return this.n; }
  @traced self(): Counter { return this; }
}
const c = new Counter(); const d = new Counter();
c.inc(1); c.inc(2); d.inc(10);
console.log(c.n, c.list, d.n, c.self() === c, c.self() === d);
export {};
