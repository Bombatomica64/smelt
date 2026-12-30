// A `function` written in a static member has its own `this`: what its call
// names, not the class.
class Counter {
  static label = "class";
  count = 5;
  static read = function (this: Counter, by: number): number { return this.count + by; };
  static arrow = (): string => this.label;
  static make(): (this: Counter) => number { return function (this: Counter): number { return this.count; }; }
  static name(): string { return this.label; }
}
const one = new Counter();
one.count = 7;
console.log(Counter.read.call(one, 1), Counter.make().call(one), Counter.arrow(), Counter.name());
