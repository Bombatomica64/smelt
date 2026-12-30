// A decorated method runs on the instance its call names: another one, and one of a subclass.
const seen: string[] = [];
function logged<This, Args extends any[], R>(value: (this: This, ...args: Args) => R, c: ClassMethodDecoratorContext) {
  return function (this: This, ...args: Args): R { seen.push(String(c.name)); return value.call(this, ...args); };
}
function bumped(value: (this: Counter, by: number) => number, _c: ClassMethodDecoratorContext) {
  return function (this: Counter, by: number): number { this.n += 1; return value.call(this, by); };
}
class Counter { constructor(public n: number) {}
  @logged add(by: number): number { this.n += by; return this.n; }
  @bumped sum(by: number): number { this.n += by; return this.n; }
  @logged self(): this { return this; } }
class Double extends Counter { factor = 2; override add(by: number): number { return super.add(by * this.factor); } }
class Plain extends Counter { tag = "p"; }
const c = new Counter(1); const d = new Counter(100); const s = new Double(10); const p = new Plain(5);
console.log(c.add(2), c.n, c.sum(3), c.n);
console.log(c.add.call(d, 5), c.n, d.n, c.sum.call(d, 1), c.n, d.n);
console.log(s.add(3), s.n, s.sum(1), s.n, c.sum.call(p, 1), p.n, p.tag);
console.log(c.self() === c, p.self() === p, c.self.call(d) === d);
console.log(seen.join());
export {};
