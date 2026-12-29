export {};

class Shape {
  constructor(public size: number) {}
  *steps(): Generator<number> { yield this.size; }
  bigger(): Shape { return new Shape(this.size + 1); }
  check(): void { if (this.size > 100) throw new Error("big"); }
}
class Holder { shape: Shape = new Shape(2); }
interface Sized { size: number }
interface Holds { shape: Sized }
const holder = new Holder();
const view: Holds = holder;

const run = (): void => {
  console.log([...holder.shape.steps()].join(), holder.shape.bigger().size);
  try { holder.shape.check(); console.log("checked"); } catch (e) { console.log(e instanceof Error && e.message); }
};
const own = {
  size: 3,
  *steps(): Generator<number> { yield 7; yield 8; },
  bigger(): Sized { return { size: 77 }; },
  check(): void { throw new Error("own check"); },
};
view.shape = own;
run();
view.shape = new Shape(9);
run();
