// A method taken as a value is the one the instance had; the call says which instance it runs on.
class Counter {
  count = 0;
  add(by: number): number { this.count += by; return this.count; }
  label(): string { return `c${this.count}`; }
  both(): string { return `${this.label()}/${this.count}`; }
}
class Loud extends Counter {
  override add(by: number): number { return super.add(by * 2) + 100; }
  override label(): string { return `loud ${super.label()}`; }
  above(): [(by: number) => number, () => string] { return [super.add, super.label]; }
}
class Louder extends Loud {
  override add(by: number): number { return super.add(by) + 1000; }
}
class Quiet extends Counter {}
const c = new Counter();
const l = new Loud();
const add = c.add;
console.log(add.call(l, 5), l.count, c.count);
console.log(add.apply(l, [1]), l.count);
const bound = c.add.bind(l);
console.log(bound(2), l.count, c.count);
console.log(c.label.call(l), c.both.call(l), new Quiet().label.call(l));
const [up, name] = l.above();
console.log(up.call(l, 3), up.call(c, 4), name.call(l), l.count, c.count);
const louder = new Louder();
const loud = l.add;
console.log(loud.call(new Loud(), 1), loud.call(louder, 1), louder.add(1), louder.count, l.count);
const held: Counter = l;
const seen = held.add;
console.log(seen.call(new Loud(), 1), seen.call(louder, 1), louder.count, l.count);
console.log(Counter.prototype.add.call(l, 1), Counter.prototype.label.call(l), l.count);
export {};
