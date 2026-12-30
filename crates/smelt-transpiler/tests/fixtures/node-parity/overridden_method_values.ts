// The only method read as a value is one a subclass overrides.
class Base {
  constructor(public base: number) {}
  show(by: number): number { return this.base + by; }
}
class Over extends Base {
  show(by: number): number { return super.show(by) * 10; }
}
const show = new Base(1).show;
const five = new Base(5);
console.log(show.call(five, 1), new Base(2).show.call(five, 2), show.bind(five)(3));
const over = new Over(7).show;
console.log(over.call(new Over(8), 1));
