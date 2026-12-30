export {};

class Shape {
  constructor(public size: number) {}
  async later(add: number): Promise<number> { return this.size + add; }
}
class Holder { shape: Shape = new Shape(2); }
interface Sized { size: number }
interface Holds { shape: Sized }
const holder = new Holder();
const view: Holds = holder;

const own = { size: 3, later: async (add: number): Promise<number> => add * 2 };
view.shape = own;
console.log(await holder.shape.later(4));
view.shape = new Shape(6);
console.log(await holder.shape.later(4));
