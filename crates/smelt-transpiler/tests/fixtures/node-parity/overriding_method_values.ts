// The only method read as a value is one that overrides, off the subclass.
class Base {
  constructor(public base: number) {}
  show(by: number): number { return this.base + by; }
}
class Over extends Base {
  show(by: number): number { return super.show(by) * 10; }
}
const over = new Over(7).show;
console.log(over.call(new Over(8), 1), new Over(2).show.call(new Over(9), 2));
