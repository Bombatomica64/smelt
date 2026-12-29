export {};

class Shape {
  constructor(public size: number) {}
  get double(): number { return this.size * 2; }
  set double(value: number) { this.size = value / 2; }
}
class Holder { shape: Shape = new Shape(2); }
interface Sized { size: number }
interface Holds { shape: Sized }
const holder = new Holder();
const view: Holds = holder;

const own = { size: 3, double: 50 };
view.shape = own;
console.log(holder.shape.double);
holder.shape.double = 8;
console.log(own.double, own.size);
view.shape = new Shape(6);
holder.shape.double = 8;
console.log(holder.shape.double, holder.shape.size);
