export {};

class Shape {
  constructor(public size: number) {}
  sum(...more: number[]): number { return more.reduce((a, b) => a + b, this.size); }
  scaled(by = 2, label?: string): string { return `${label ?? "none"}:${this.size * by}`; }
  fill(into: number[]): void { into.push(this.size); }
  map<U>(change: (size: number) => U): U { return change(this.size); }
}
class Holder { shape: Shape = new Shape(2); }
interface Sized { size: number }
interface Holds { shape: Sized }
const holder = new Holder();
const view: Holds = holder;

const run = (): void => {
  const list = [1];
  holder.shape.fill(list);
  console.log(holder.shape.sum(), holder.shape.sum(1, 2), list.join(), holder.shape.size);
  console.log(holder.shape.scaled(), holder.shape.scaled(3), holder.shape.scaled(4, "x"));
  console.log(holder.shape.map((size) => `<${size}>`), holder.shape.map((size) => size + 1));
};
const own = {
  size: 3,
  sum(...more: number[]): number { return more.length * 1000 + this.size; },
  scaled(by = 7, label?: string): string { return `own ${label ?? "no label"} ${by}`; },
  fill(into: number[]): void { into.push(-1); this.size += 1; },
  map<U>(change: (size: number) => U): U { return change(-this.size); },
};
view.shape = own;
run();
view.shape = new Shape(9);
run();
