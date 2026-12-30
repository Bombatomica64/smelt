export {};

class Shape {
  constructor(public size: number) {}
  area(): number { return this.size * this.size; }
}
class Holder { shape: Shape = new Shape(2); }
interface Sized { size: number }
interface Holds { shape: Sized }
const holder = new Holder();
const view: Holds = holder;

const say = (act: () => unknown): string => {
  try { return String(act()); } catch (e) { return e instanceof TypeError ? "TypeError" : "other"; }
};
const own = { size: 3, area(): number { return 100 + this.size; } };
view.shape = own;
console.log(say(() => holder.shape.area()), view.shape === own, holder.shape.size);
view.shape = { size: 4 };
console.log(say(() => holder.shape.area()));
view.shape = new Shape(6);
console.log(say(() => holder.shape.area()));
